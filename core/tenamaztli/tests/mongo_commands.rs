//! Comandos de `mongosh` contra el `MongoDB` de `docker-compose.yml`. Se ejecutan
//! con `make test-integration`.

use std::sync::Arc;

use mongodb::bson::{Document, doc};
use tenamaztli::{
    CellFilter, ColumnSort, ConnectionConfig, ConnectionError, ConnectionManager,
    ConnectionObserver, Engine, FilterOperator, QueryPage, QueryRequest, Refinement, RowRequest,
    split_mongo,
};

const ID: &str = "comandos";
const PASSWORD: &str = "comalli-test";

/// Claves sin comillas, un comentario y dos comandos en la misma línea.
const SCRIPT: &str = r#"db.tarjetas.updateOne(
     {
       clave: "BANNER",
       enlace: "ABRIR"
     },
     {
       $set: {
        status: "DESHABILITADO",
        mensaje: "En mantenimiento. Intenta más tarde."
      }
    }
  ); db.adicionales.updateOne(
    {
       tarjeta: "CARRUSEL",
       posicion: 0 // Primera del carrusel
     },
     {
       $set: {
        status: "DESHABILITADO"
      }
    }
  );"#;

struct SilentObserver;

impl ConnectionObserver for SilentObserver {
    fn connection_closed_by_inactivity(&self, _id: String) {}
}

struct Session {
    manager: ConnectionManager,
    database: mongodb::Database,
}

impl Session {
    async fn open(database: &str, read_only: bool) -> Result<Self, ConnectionError> {
        let uri = format!("mongodb://root:{PASSWORD}@127.0.0.1:37017");
        let client = mongodb::Client::with_uri_str(uri).await?;
        let database = client.database(database);
        database.drop().await?;
        let manager = ConnectionManager::new(Arc::new(SilentObserver));
        let config = ConnectionConfig {
            engine: Engine::MongoDb,
            host: "127.0.0.1".into(),
            port: 37017,
            username: Some("root".into()),
            password: Some(PASSWORD.into()),
            read_only,
            ..Default::default()
        };
        manager.connect(ID.into(), config).await?;
        Ok(Self { manager, database })
    }

    async fn seed(
        &self,
        collection: &str,
        documents: Vec<Document>,
    ) -> Result<(), ConnectionError> {
        let collection = self.database.collection::<Document>(collection);
        collection.insert_many(documents).await?;
        Ok(())
    }

    async fn find(
        &self,
        collection: &str,
        filter: Document,
    ) -> Result<Option<Document>, ConnectionError> {
        let collection = self.database.collection::<Document>(collection);
        Ok(collection.find_one(filter).await?)
    }

    fn request(&self, text: &str) -> QueryRequest {
        QueryRequest {
            id: text.into(),
            text: text.into(),
            target: Some(format!("{}.elegida", self.database.name())),
            ..Default::default()
        }
    }

    async fn send(&self, request: QueryRequest) -> Result<QueryPage, ConnectionError> {
        self.manager.query(ID.into(), request).await
    }

    async fn run(&self, text: &str) -> Result<QueryPage, ConnectionError> {
        self.send(self.request(text)).await
    }

    async fn page_sizes(&self, text: &str) -> Result<Vec<usize>, ConnectionError> {
        let mut request = self.request(text);
        let mut sizes = Vec::new();
        loop {
            let page = self.send(request.clone()).await?;
            sizes.push(page.rows.len());
            if page.next_cursor.is_none() {
                return Ok(sizes);
            }
            request.cursor = page.next_cursor;
        }
    }

    async fn summary(&self, text: &str) -> Result<String, ConnectionError> {
        Ok(self.run(text).await?.summary.unwrap_or_default())
    }
}

fn numbers(amount: i32) -> Vec<Document> {
    (0..amount).map(|n| doc! { "_id": n, "n": n }).collect()
}

fn column(page: &QueryPage, name: &str) -> Vec<String> {
    let index = page.columns.iter().position(|column| column == name);
    let cells = page.rows.iter().map(|row| row[index?].clone());
    cells.map(Option::unwrap_or_default).collect()
}

#[tokio::test]
#[ignore = "requiere docker-compose"]
async fn runs_a_pasted_script_on_the_collections_it_names() {
    let session = Session::open("comandos_script", false).await.unwrap();
    let card = doc! { "clave": "BANNER", "enlace": "ABRIR", "status": "ACTIVO", "orden": 1 };
    session.seed("tarjetas", vec![card]).await.unwrap();
    let slides = (0..2).map(|n| doc! { "tarjeta": "CARRUSEL", "posicion": n, "status": "ACTIVO" });
    session.seed("adicionales", slides.collect()).await.unwrap();

    let units: Vec<u16> = SCRIPT.encode_utf16().collect();
    let mut summaries = Vec::new();
    for span in split_mongo(SCRIPT) {
        let start = span.start as usize;
        let command = String::from_utf16_lossy(&units[start..start + span.length as usize]);
        summaries.push(session.summary(&command).await.unwrap());
    }

    assert_eq!(
        summaries,
        [
            "tarjetas: 1 encontrado, 1 modificado",
            "adicionales: 1 encontrado, 1 modificado"
        ]
    );
    let card = session.find("tarjetas", doc! {}).await.unwrap().unwrap();
    assert_eq!(card.get_str("status").unwrap(), "DESHABILITADO");
    assert_eq!(
        card.get_str("mensaje").unwrap(),
        "En mantenimiento. Intenta más tarde."
    );
    assert_eq!(card.get_i32("orden").unwrap(), 1);
    let second = session
        .find("adicionales", doc! { "posicion": 1 })
        .await
        .unwrap();
    assert_eq!(second.unwrap().get_str("status").unwrap(), "ACTIVO");
}

#[tokio::test]
#[ignore = "requiere docker-compose"]
async fn writes_and_says_what_changed() {
    let session = Session::open("comandos_escritura", false).await.unwrap();
    for (text, summary) in [
        ("db.t.insertOne({a: 1})", "t: 1 creado"),
        ("db.t.insertMany([{a: 1}, {a: 2}])", "t: 2 creados"),
        (
            "db.t.updateMany({a: 1}, {$set: {b: [1, 5]}})",
            "t: 2 encontrados, 2 modificados",
        ),
        (
            "db.t.updateMany({a: 1}, {$set: {b: [1, 5]}})",
            "t: 2 encontrados, 0 modificados",
        ),
        (
            "db.t.updateOne({a: 9}, {$set: {b: 1}})",
            "t: ningún documento coincide con el filtro",
        ),
        (
            "db.t.updateOne({a: 9}, {$set: {b: 1}}, {upsert: true})",
            "t: 1 creado",
        ),
        (
            "db.t.updateOne({a: 1}, {$set: {'b.$[x]': 0}}, {arrayFilters: [{x: {$gt: 3}}]})",
            "t: 1 encontrado, 1 modificado",
        ),
        (
            "db.t.updateOne({a: 2}, [{$set: {doble: {$multiply: ['$a', 2]}}}])",
            "t: 1 encontrado, 1 modificado",
        ),
        ("db.t.deleteOne({a: 1})", "t: 1 borrado"),
        (
            "db.t.aggregate([{$match: {a: 2}}, {$out: 'copia'}])",
            "t: resultado guardado en la colección de destino",
        ),
        ("db.t.deleteMany({})", "t: 3 borrados"),
    ] {
        assert_eq!(session.summary(text).await.unwrap(), summary, "{text}");
    }
    let copy = session.find("copia", doc! {}).await.unwrap().unwrap();
    assert_eq!(copy.get_i32("doble").unwrap(), 4);
}

#[tokio::test]
#[ignore = "requiere docker-compose"]
async fn read_only_connections_reject_commands_that_write() {
    let session = Session::open("comandos_lectura", true).await.unwrap();
    session.seed("t", numbers(1)).await.unwrap();
    for text in [
        "db.t.insertOne({})",
        "db.t.insertMany([{}])",
        "db.t.updateOne({}, {$set: {n: 5}})",
        "db.t.updateMany({}, {$set: {n: 5}})",
        "db.t.deleteOne({})",
        "db.t.deleteMany({})",
        "db.t.aggregate([{$out: 'copia'}])",
        "db.t.aggregate([{$merge: 'copia'}])",
    ] {
        assert_eq!(session.run(text).await, Err(ConnectionError::ReadOnly));
    }
    assert_eq!(session.run("db.t.find()").await.unwrap().rows.len(), 1);
    assert_eq!(session.find("copia", doc! {}).await.unwrap(), None);
}

#[tokio::test]
#[ignore = "requiere docker-compose"]
async fn reads_by_pages_within_the_limit_of_the_command() {
    let session = Session::open("comandos_paginas", false).await.unwrap();
    session.seed("t", numbers(450)).await.unwrap();
    for (text, sizes) in [
        ("db.t.find()", vec![200, 200, 50]),
        (
            "db.t.find().sort({n: -1}).skip(5).limit(250)",
            vec![200, 50],
        ),
        ("db.t.find().limit(200)", vec![200]),
        ("db.t.findOne({n: 7})", vec![1]),
        ("db.t.aggregate([{$match: {n: {$lt: 210}}}])", vec![200, 10]),
    ] {
        let found = session.page_sizes(text).await.unwrap();
        assert_eq!(found, sizes, "{text}");
    }
}

#[tokio::test]
#[ignore = "requiere docker-compose"]
async fn the_filters_of_the_table_apply_to_the_result() {
    let session = Session::open("comandos_filtros", false).await.unwrap();
    session.seed("t", numbers(20)).await.unwrap();
    let refinement = Refinement {
        filters: vec![CellFilter {
            column: "n".into(),
            operator: FilterOperator::AtLeast,
            value: Some("3".into()),
        }],
        sort: Some(ColumnSort {
            column: "n".into(),
            is_descending: true,
        }),
    };
    for (text, expected) in [
        ("db.t.find({n: {$lt: 6}})", "5,4,3"),
        ("db.t.find().sort({n: 1}).limit(5)", "4,3"),
        ("db.t.aggregate([{$match: {n: {$lt: 5}}}])", "4,3"),
    ] {
        let mut request = session.request(text);
        request.refinement = refinement.clone();
        let page = session.send(request).await.unwrap();
        assert_eq!(column(&page, "n").join(","), expected, "{text}");
    }
    let mut write = session.request("db.t.deleteOne({})");
    write.refinement = refinement;
    assert!(session.send(write).await.is_err());
}

#[tokio::test]
#[ignore = "requiere docker-compose"]
async fn only_whole_documents_of_a_collection_can_be_edited() {
    let session = Session::open("comandos_edicion", false).await.unwrap();
    session.seed("t", numbers(1)).await.unwrap();
    for (text, source, is_editable) in [
        ("{}", Some("comandos_edicion.elegida"), true),
        ("db.t.find()", Some("comandos_edicion.t"), true),
        ("db.t.find({}, {n: 1})", Some("comandos_edicion.t"), false),
        ("db.t.aggregate([])", None, false),
    ] {
        session
            .seed("elegida", vec![doc! { "n": 1 }])
            .await
            .unwrap();
        let page = session.run(text).await.unwrap();
        assert_eq!(page.source.as_deref(), source, "{text}");
        assert_eq!(page.row_ids.is_empty(), source.is_none(), "{text}");
        let row = RowRequest {
            query: session.request(text),
            index: 0,
            columns: page.columns,
            cells: page.rows[0].clone(),
            row_id: String::new(),
        };
        let full = session.manager.full_row(ID.into(), row).await.unwrap();
        assert_eq!(full.is_editable, is_editable, "{text}");
    }
}
