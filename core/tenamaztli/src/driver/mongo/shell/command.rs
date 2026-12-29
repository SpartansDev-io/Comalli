use mongodb::bson::{Bson, Document};
use mongodb::options::UpdateModifications;

use super::super::invalid_query;
use super::arguments::{Arguments, into_documents};
use super::value::Parser;
use crate::error::{ConnectionError, Result};

const METHODS: [&str; 9] = [
    "find",
    "findOne",
    "aggregate",
    "insertOne",
    "insertMany",
    "updateOne",
    "updateMany",
    "deleteOne",
    "deleteMany",
];
const CURSOR_METHODS: [&str; 6] = ["sort", "limit", "skip", "projection", "toArray", "pretty"];
/// Etapas que guardan el resultado en una colección.
const OUTPUT_STAGES: [&str; 2] = ["$out", "$merge"];

pub struct Command {
    pub collection: String,
    pub action: Action,
}

#[derive(Debug)]
pub enum Action {
    Read(Read),
    Write(Write),
}

#[derive(Debug)]
pub enum Read {
    Find(Box<Find>),
    Aggregate(Vec<Document>),
}

#[derive(Debug, Default)]
pub struct Find {
    pub filter: Document,
    pub projection: Option<Document>,
    pub sort: Option<Document>,
    pub skip: u64,
    pub limit: Option<u64>,
}

#[derive(Debug)]
pub enum Write {
    Insert(Vec<Document>),
    Update(Box<Update>),
    Delete {
        filter: Document,
        is_many: bool,
    },
    /// Un `aggregate` que termina en `$out` o `$merge`.
    Output(Vec<Document>),
}

#[derive(Debug)]
pub struct Update {
    pub filter: Document,
    pub modifications: UpdateModifications,
    pub is_many: bool,
    pub is_upsert: bool,
    pub array_filters: Option<Vec<Document>>,
}

impl Command {
    /// Un solo comando. Nada llega al servidor si algo no se entiende.
    pub fn parse(text: &str) -> Result<Self> {
        let mut parser = Parser::new(text);
        parser.word()?;
        let (collection, method) = parse_path(&mut parser)?;
        let mut action = parse_action(method, parser.arguments()?)?;
        // `findOne` devuelve un documento, no un cursor.
        while method != "findOne" && parser.take(".") {
            let method = known(parser.word()?, &CURSOR_METHODS)?;
            let arguments = Arguments::new(method, parser.arguments()?);
            refine(&mut action, method, arguments)?;
        }
        parser.take(";");
        parser.expect_end()?;
        Ok(Self { collection, action })
    }
}

/// Lo que va entre `db` y los argumentos. El nombre de la colección puede llevar
/// puntos, así que el método es la última palabra.
fn parse_path<'a>(parser: &mut Parser<'a>) -> Result<(String, &'a str)> {
    let mut names: Vec<String> = Vec::new();
    loop {
        if parser.take("[") {
            names.push(collection_name(parser.value()?)?);
            parser.expect("]")?;
            continue;
        }
        parser.expect(".")?;
        let name = parser.word()?;
        if !parser.is_at("(") {
            names.push(name.to_owned());
        } else if names.is_empty() && name == "getCollection" {
            let mut arguments = parser.arguments()?;
            let name = arguments.pop().unwrap_or(Bson::Null);
            names.push(collection_name(name)?);
        } else if names.is_empty() {
            return Err(unavailable(&format!("db.{name}()"), &METHODS));
        } else {
            return Ok((names.join("."), name));
        }
    }
}

fn collection_name(value: Bson) -> Result<String> {
    match value {
        Bson::String(name) if !name.is_empty() => Ok(name),
        _ => Err(invalid_query("el nombre de la colección debe ser un texto")),
    }
}

fn unavailable(name: &str, available: &[&str]) -> ConnectionError {
    let available = available.join(", ");
    invalid_query(format!(
        "{name} no está disponible. Puedes usar: {available}"
    ))
}

fn known(name: &str, available: &'static [&'static str]) -> Result<&'static str> {
    available
        .iter()
        .find(|method| **method == name)
        .copied()
        .ok_or_else(|| unavailable(name, available))
}

fn parse_action(method: &str, values: Vec<Bson>) -> Result<Action> {
    let method = known(method, &METHODS)?;
    let mut arguments = Arguments::new(method, values);
    let is_many = method.ends_with("Many");
    let action = match method {
        "find" | "findOne" => Action::Read(Read::Find(Box::new(Find {
            filter: arguments
                .optional_document("el filtro")?
                .unwrap_or_default(),
            projection: arguments.optional_document("la proyección")?,
            limit: (method == "findOne").then_some(1),
            ..Default::default()
        }))),
        "aggregate" => aggregate(arguments.documents("el pipeline")?),
        "insertOne" => Action::Write(Write::Insert(vec![arguments.document("el documento")?])),
        "insertMany" => Action::Write(Write::Insert(arguments.documents("el contenido")?)),
        "updateOne" | "updateMany" => {
            Action::Write(Write::Update(Box::new(update(&mut arguments, is_many)?)))
        }
        _ => Action::Write(Write::Delete {
            filter: arguments.document("el filtro")?,
            is_many,
        }),
    };
    arguments.finish()?;
    Ok(action)
}

fn aggregate(pipeline: Vec<Document>) -> Action {
    let writes = pipeline
        .iter()
        .flat_map(Document::keys)
        .any(|stage| OUTPUT_STAGES.contains(&stage.as_str()));
    if writes {
        Action::Write(Write::Output(pipeline))
    } else {
        Action::Read(Read::Aggregate(pipeline))
    }
}

fn update(arguments: &mut Arguments, is_many: bool) -> Result<Update> {
    let mut update = Update {
        filter: arguments.document("el filtro")?,
        modifications: arguments.update()?,
        is_many,
        is_upsert: false,
        array_filters: None,
    };
    let options = arguments.optional_document("las opciones")?;
    for (name, value) in options.unwrap_or_default() {
        let is_known = match (name.as_str(), value) {
            ("upsert", Bson::Boolean(value)) => {
                update.is_upsert = value;
                true
            }
            ("arrayFilters", value) => {
                update.array_filters = into_documents(value);
                update.array_filters.is_some()
            }
            _ => false,
        };
        if !is_known {
            let option = format!("la opción «{name}» con ese valor");
            return Err(unavailable(&option, &["upsert", "arrayFilters"]));
        }
    }
    Ok(update)
}

/// Lo que se encadena a una lectura, como `.sort({…}).limit(5)`.
fn refine(action: &mut Action, method: &str, mut arguments: Arguments) -> Result<()> {
    let is_decorative = matches!(method, "toArray" | "pretty");
    match action {
        Action::Read(_) if is_decorative => {}
        Action::Read(Read::Find(find)) => match method {
            "sort" => find.sort = Some(arguments.document("el orden")?),
            "projection" => find.projection = Some(arguments.document("la proyección")?),
            "skip" => find.skip = arguments.count()?,
            // Para `MongoDB`, un límite de cero es no tener límite.
            _ => find.limit = Some(arguments.count()?).filter(|limit| *limit > 0),
        },
        _ => {
            return Err(invalid_query(format!(
                ".{method}() solo se puede usar después de find()"
            )));
        }
    }
    arguments.finish()
}

#[cfg(test)]
mod tests {
    use mongodb::bson::doc;

    use super::*;

    fn collection(text: &str) -> String {
        Command::parse(text).unwrap().collection
    }

    #[test]
    fn finds_the_collection() {
        assert_eq!(collection("db.pedidos.find()"), "pedidos");
        assert_eq!(collection("db . pedidos\n .find ( ) ;"), "pedidos");
        assert_eq!(collection("db.a.b.find()"), "a.b");
        assert_eq!(collection("db['a-b'].find()"), "a-b");
        assert_eq!(collection("db.getCollection('a.b').find()"), "a.b");
        assert_eq!(collection("db.db.find()"), "db");
    }

    #[test]
    fn reads_an_update_with_its_options() {
        let command = Command::parse(
            "db.t.updateMany({a: 1}, {$set: {'b.$[x]': 2}}, {upsert: true, arrayFilters: [{x: 1}]})",
        );
        let Action::Write(Write::Update(update)) = command.unwrap().action else {
            panic!("no es un cambio");
        };
        assert_eq!(update.filter, doc! { "a": 1 });
        assert!(matches!(
            update.modifications,
            UpdateModifications::Document(change) if change == doc! { "$set": { "b.$[x]": 2 } }
        ));
        assert!(update.is_many && update.is_upsert);
        assert_eq!(update.array_filters, Some(vec![doc! { "x": 1 }]));
    }

    #[test]
    fn reads_a_find_with_its_chain() {
        let command = Command::parse(
            "db.t.find({a: 1}, {b: 1}).sort({b: -1}).skip(2).limit(5).toArray().pretty()",
        );
        let Action::Read(Read::Find(find)) = command.unwrap().action else {
            panic!("no es una lectura");
        };
        assert_eq!(find.filter, doc! { "a": 1 });
        assert_eq!(find.projection, Some(doc! { "b": 1 }));
        assert_eq!(find.sort, Some(doc! { "b": -1 }));
        assert_eq!((find.skip, find.limit), (2, Some(5)));
    }

    #[test]
    fn an_aggregate_that_saves_its_result_is_a_write() {
        for (text, writes) in [
            ("db.t.aggregate([{$match: {a: '$out'}}])", false),
            ("db.t.aggregate([{$match: {}}, {$out: 'copia'}])", true),
            ("db.t.aggregate([{$merge: {into: 'copia'}}])", true),
            ("db.t.aggregate([{'$\\u006fut': 'copia'}])", true),
        ] {
            let action = Command::parse(text).unwrap().action;
            assert_eq!(matches!(action, Action::Write(_)), writes, "{text}");
        }
    }

    #[test]
    fn rejects_what_it_cannot_run_exactly_as_written() {
        for text in [
            "db.dropDatabase()",
            "db.t.drop()",
            "db.t",
            "db.t.find",
            "db.t.find({}, {}, {})",
            "db.t.find([])",
            "db.t.find().limit(-1)",
            "db.t.find().hint({a: 1})",
            "db.t.findOne().sort({a: 1})",
            "db.t.deleteMany()",
            "db.t.deleteMany({}).limit(1)",
            "db.t.deleteOne({a: 1}, {collation: {}})",
            "db.t.updateOne({a: 1})",
            "db.t.updateOne({a: 1}, {})",
            "db.t.updateOne({a: 1}, {status: 'x'})",
            "db.t.updateOne({a: 1}, [])",
            "db.t.updateOne({a: 1}, {$set: {b: 1}}, {upsert: 1})",
            "db.t.updateOne({a: 1}, {$set: {b: 1}}, {arrayFilters: 1})",
            "db.t.updateOne({a: 1}, {$set: {b: 1}}, {arrayFilters: [1]})",
            "db.t.insertMany([1])",
            "db.t.find() db.t.find()",
        ] {
            assert!(Command::parse(text).is_err(), "{text}");
        }
    }
}
