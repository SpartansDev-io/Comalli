//! Cambios de estructura contra los servidores de `docker-compose.yml`. Se
//! ejecuta con `make test-integration`.

use std::sync::Arc;

use tenamaztli::{
    AlterRequest, ColumnDefinition, ConnectionConfig, ConnectionError, ConnectionManager,
    ConnectionObserver, DatabaseObject, Engine, ForeignKey, IndexDefinition, ObjectKind,
    QueryRequest, SqlDialect, TableChange, TablePath, TableStructure, collection_index_command,
    replace_object_sql, table_change_sql,
};

const ID: &str = "estructura";

struct SilentObserver;

impl ConnectionObserver for SilentObserver {
    fn connection_closed_by_inactivity(&self, _id: String) {}
}

struct Session {
    manager: ConnectionManager,
    dialect: SqlDialect,
}

impl Session {
    async fn open(engine: Engine, read_only: bool) -> Result<Self, ConnectionError> {
        let (port, username, dialect) = match engine {
            Engine::Postgres => (35432, "postgres", SqlDialect::Postgres),
            Engine::MongoDb => (37017, "root", SqlDialect::MySql),
            _ => (33306, "root", SqlDialect::MySql),
        };
        let manager = ConnectionManager::new(Arc::new(SilentObserver));
        let config = ConnectionConfig {
            engine,
            host: "127.0.0.1".into(),
            port,
            username: Some(username.into()),
            password: Some("comalli-test".into()),
            read_only,
            ..Default::default()
        };
        manager.connect(ID.into(), config).await?;
        Ok(Self { manager, dialect })
    }

    async fn run(&self, sql: &str) -> Result<(), ConnectionError> {
        let request = QueryRequest {
            id: sql.into(),
            text: sql.into(),
            target: Some("comalli".into()),
            ..Default::default()
        };
        self.manager.query(ID.into(), request).await.map(drop)
    }

    async fn alter(
        &self,
        statements: Vec<String>,
        undo: Option<String>,
    ) -> Result<(), ConnectionError> {
        let request = AlterRequest {
            id: "alter".into(),
            target: Some("comalli".into()),
            statements,
            undo,
        };
        self.manager.alter(ID.into(), request).await
    }

    fn table(&self, name: &str) -> TablePath {
        TablePath {
            database: "comalli".into(),
            schema: (self.dialect == SqlDialect::Postgres).then(|| "public".into()),
            name: name.into(),
        }
    }

    async fn structure(&self, name: &str) -> Result<TableStructure, ConnectionError> {
        self.manager.structure(ID.into(), self.table(name)).await
    }

    async fn change(&self, table: &str, changes: &[TableChange]) -> Result<(), ConnectionError> {
        let statements = table_change_sql(&self.table(table), changes, self.dialect);
        self.alter(statements, None).await
    }

    async fn object(&self, name: &str) -> Result<Option<DatabaseObject>, ConnectionError> {
        let objects = self.manager.objects(ID.into(), Some("comalli".into()));
        Ok(objects
            .await?
            .into_iter()
            .find(|object| object.name == name))
    }

    async fn definition(&self, object: &DatabaseObject) -> Result<String, ConnectionError> {
        self.manager
            .definition(ID.into(), Some("comalli".into()), object.clone())
            .await
    }
}

fn index(name: &str, columns: &[&str]) -> IndexDefinition {
    IndexDefinition {
        name: name.into(),
        columns: columns.iter().map(|&column| column.into()).collect(),
        is_unique: true,
        is_primary: false,
        is_constraint: false,
    }
}

async fn create_tables(session: &Session) -> Result<TableStructure, ConnectionError> {
    for sql in [
        "DROP TABLE IF EXISTS est_hija",
        "DROP TABLE IF EXISTS est_hija2",
        "DROP TABLE IF EXISTS est_madre",
        "CREATE TABLE est_madre (id INT PRIMARY KEY)",
        "CREATE TABLE est_hija (id INT PRIMARY KEY, nota VARCHAR(10) NOT NULL DEFAULT 'x', m INT)",
    ] {
        session.run(sql).await?;
    }
    session.structure("est_hija").await
}

fn drop_key() -> TableChange {
    TableChange::DropForeignKey {
        name: "est_fk".into(),
    }
}

/// Un cambio de cada clase, para una tabla recién creada.
fn every_change(original: &ColumnDefinition, key: &ForeignKey) -> [TableChange; 5] {
    let edited = ColumnDefinition {
        name: "texto".into(),
        data_type: "varchar(50)".into(),
        is_nullable: true,
        default_value: None,
        ..original.clone()
    };
    let added = ColumnDefinition {
        name: "total".into(),
        data_type: "decimal(10,2)".into(),
        is_nullable: false,
        default_value: Some("0".into()),
        extra: String::new(),
    };
    [
        TableChange::ChangeColumn {
            original: original.clone(),
            edited,
        },
        TableChange::AddColumn { column: added },
        TableChange::AddIndex {
            index: index("est_unico", &["m", "total"]),
        },
        TableChange::AddForeignKey { key: key.clone() },
        TableChange::Rename {
            name: "est_hija2".into(),
        },
    ]
}

#[tokio::test]
#[ignore = "requiere docker-compose"]
async fn changes_columns_indexes_and_foreign_keys() {
    for engine in [Engine::MySql, Engine::Postgres] {
        let session = Session::open(engine, false).await.unwrap();
        let before = create_tables(&session).await.unwrap();
        let original = &before.columns[1];
        assert!(!original.is_nullable && before.indexes[0].is_primary);
        let default = original.default_value.as_deref();
        assert!(default.unwrap().starts_with("'x'"));
        let key = ForeignKey {
            name: "est_fk".into(),
            columns: vec!["m".into()],
            table: session.table("est_madre"),
            referenced_columns: vec!["id".into()],
            on_delete: "CASCADE".into(),
        };
        let changes = every_change(original, &key);
        session.change("est_hija", &changes).await.unwrap();

        let after = session.structure("est_hija2").await.unwrap();
        let names: Vec<&str> = after.columns.iter().map(|it| it.name.as_str()).collect();
        assert_eq!(names, ["id", "texto", "m", "total"]);
        assert!(after.columns[1].is_nullable && after.columns[1].data_type.contains("50"));
        assert_eq!(after.foreign_keys, [key]);
        let unique = after.indexes.iter().find(|it| it.name == "est_unico");
        let index = unique.unwrap().clone();
        assert_eq!(index.columns, ["m", "total"]);

        // Si algo falla, no se aplica nada.
        let drop_column = |name: &str| TableChange::DropColumn { name: name.into() };
        let broken = [drop_key(), drop_column("no_existe")];
        assert!(session.change("est_hija2", &broken).await.is_err());
        let intact = session.structure("est_hija2").await.unwrap();
        assert_eq!(intact.foreign_keys.len(), 1);

        let undo = [
            drop_key(),
            TableChange::DropIndex { index },
            drop_column("total"),
        ];
        session.change("est_hija2", &undo).await.unwrap();
        let last = session.structure("est_hija2").await.unwrap();
        assert_eq!((last.columns.len(), last.foreign_keys.len()), (3, 0));
    }
}

#[tokio::test]
#[ignore = "requiere docker-compose"]
async fn mysql_edits_a_procedure_and_restores_it_if_the_new_one_fails() {
    let session = Session::open(Engine::MySql, false).await.unwrap();
    let create = |value: u8| {
        format!("CREATE PROCEDURE est_proc()\nBEGIN\n  SELECT {value};\n  SELECT 2;\nEND")
    };
    let _ = session.run("DROP PROCEDURE IF EXISTS est_proc").await;
    session.alter(vec![create(1)], None).await.unwrap();
    let object = session.object("est_proc").await.unwrap().unwrap();
    assert_eq!(object.kind, ObjectKind::Procedure);
    let original = session.definition(&object).await.unwrap();
    assert!(original.contains("SELECT 1;"));

    let edited = original.replace("SELECT 1", "SELECT 7");
    let statements = replace_object_sql(&object, "comalli", edited, SqlDialect::MySql);
    session
        .alter(statements, Some(original.clone()))
        .await
        .unwrap();
    let current = session.definition(&object).await.unwrap();
    assert!(current.contains("SELECT 7;"));

    let broken = replace_object_sql(&object, "comalli", "CREATE PROC".into(), SqlDialect::MySql);
    assert!(session.alter(broken, Some(current.clone())).await.is_err());
    assert_eq!(session.definition(&object).await.unwrap(), current);
}

#[tokio::test]
#[ignore = "requiere docker-compose"]
async fn lists_and_reads_triggers_views_and_functions() {
    let mysql = Session::open(Engine::MySql, false).await.unwrap();
    let postgres = Session::open(Engine::Postgres, false).await.unwrap();
    for session in [&mysql, &postgres] {
        for sql in [
            "DROP VIEW IF EXISTS est_vista",
            "DROP TABLE IF EXISTS est_origen",
            "CREATE TABLE est_origen (id INT PRIMARY KEY)",
            "CREATE VIEW est_vista AS SELECT id FROM est_origen",
        ] {
            session.run(sql).await.unwrap();
        }
    }
    let trigger = "CREATE TRIGGER est_trigger BEFORE INSERT ON est_origen FOR EACH ROW";
    mysql
        .alter(vec![format!("{trigger} SET NEW.id = NEW.id + 1")], None)
        .await
        .unwrap();
    let function = "CREATE OR REPLACE FUNCTION est_funcion() RETURNS trigger LANGUAGE plpgsql \
         AS $$ BEGIN RETURN NEW; END $$";
    postgres
        .alter(
            vec![
                function.into(),
                format!("{trigger} EXECUTE FUNCTION est_funcion()"),
            ],
            None,
        )
        .await
        .unwrap();

    for session in [&mysql, &postgres] {
        for name in ["est_vista", "est_trigger"] {
            let object = session.object(name).await.unwrap().unwrap();
            let original = session.definition(&object).await.unwrap();
            let statements =
                replace_object_sql(&object, "comalli", original.clone(), session.dialect);
            session.alter(statements, None).await.unwrap();
            assert_eq!(session.definition(&object).await.unwrap(), original);
        }
    }
    let object = postgres.object("est_funcion").await.unwrap().unwrap();
    let definition = postgres.definition(&object).await.unwrap();
    assert!(definition.contains("RETURN NEW"));
}

#[tokio::test]
#[ignore = "requiere docker-compose"]
async fn mongo_creates_and_drops_indexes() {
    let session = Session::open(Engine::MongoDb, false).await.unwrap();
    let new = index("est_indice", &["a", "b"]);
    let target = "estructura.docs";
    let table = TablePath {
        database: "estructura".into(),
        schema: None,
        name: "docs".into(),
    };
    for (is_dropped, count) in [(false, 2), (true, 1)] {
        let request = AlterRequest {
            id: "indice".into(),
            target: Some(target.into()),
            statements: vec![collection_index_command("docs", &new, is_dropped)],
            undo: None,
        };
        session.manager.alter(ID.into(), request).await.unwrap();
        let structure = session.manager.structure(ID.into(), table.clone());
        assert_eq!(structure.await.unwrap().indexes.len(), count);
    }
}

#[tokio::test]
#[ignore = "requiere docker-compose"]
async fn read_only_connections_never_change_structure() {
    for engine in [Engine::MySql, Engine::Postgres, Engine::MongoDb] {
        let session = Session::open(engine, true).await.unwrap();
        let outcome = session
            .alter(vec!["CREATE TABLE x (a INT)".into()], None)
            .await;
        assert_eq!(outcome, Err(ConnectionError::ReadOnly));
    }
}
