import Foundation

/// Ventana de estructura abierta sobre una conexión.
enum WorkspaceSheet: Identifiable, Hashable {
    case table(TablePath)
    case object(DatabaseObject, database: String)
    case newObject(ObjectKind, database: String)
    case purge(KeyPurge)

    var id: Self { self }
}

extension Workspace {
    func path(of table: TableInfo, in database: String) -> TablePath {
        TablePath(database: database, schema: table.schema, name: table.name)
    }

    /// La tabla de un elemento del árbol; en MongoDB, la colección.
    func path(of item: SidebarItem) -> TablePath? {
        switch item {
        case .table(_, let name, let database):
            return schemas[database]?.first { $0.displayName == name }.map { path(of: $0, in: database) }
        case .collection(_, let target) where profile.engine == .mongodb:
            let database = target.split(separator: ".").first.map(String.init) ?? target
            return TablePath(database: database, schema: nil, name: collectionName(target))
        case .connection, .database, .collection, .object:
            return nil
        }
    }

    func structure(of table: TablePath) async throws -> TableStructure {
        guard let library else { throw ConnectionError.NotConnected }
        return try await library.structure(of: table, on: profile)
    }

    func statements(for changes: [TableChange], on table: TablePath) -> [String] {
        if let dialect = profile.engine.dialect {
            return tableChangeSql(table: table, changes: changes, dialect: dialect)
        }
        return changes.compactMap { change in
            switch change {
            case .addIndex(let index):
                collectionIndexCommand(collection: table.name, index: index, isDropped: false)
            case .dropIndex(let index):
                collectionIndexCommand(collection: table.name, index: index, isDropped: true)
            default:
                nil
            }
        }
    }

    func apply(_ changes: [TableChange], to table: TablePath) async throws {
        let target = profile.engine.dialect == nil ? "\(table.database).\(table.name)" : table.database
        try await alter(statements(for: changes, on: table), undo: nil, in: target)
    }

    func loadObjects(of database: String) async {
        guard objects[database] == nil, let library else { return }
        do {
            objects[database] = try await library.objects(in: database, on: profile)
            objectErrors[database] = nil
        } catch is CancellationError {
            return
        } catch {
            objectErrors[database] = error.localizedDescription
        }
    }

    func definition(of object: DatabaseObject, in database: String) async throws -> String {
        guard let library else { throw ConnectionError.NotConnected }
        return try await library.definition(of: object, in: database, on: profile)
    }

    func create(_ definition: String, in database: String) async throws {
        try await alter([definition], undo: nil, in: database)
    }

    /// Si el código nuevo falla, vuelve a crear el anterior.
    func replace(
        _ object: DatabaseObject,
        original: String,
        with definition: String,
        in database: String
    ) async throws {
        guard let dialect = profile.engine.dialect else { return }
        let statements = replaceObjectSql(
            object: object,
            database: database,
            definition: definition,
            dialect: dialect
        )
        try await alter(statements, undo: original, in: database)
    }

    func drop(_ object: DatabaseObject, in database: String) async throws {
        guard let dialect = profile.engine.dialect else { return }
        try await alter(
            [dropObjectSql(object: object, database: database, dialect: dialect)],
            undo: nil,
            in: database
        )
    }

    private func alter(_ statements: [String], undo: String?, in target: String) async throws {
        guard let library else { throw ConnectionError.NotConnected }
        guard !profile.isReadOnly else { throw CellEditError.readOnly }
        guard !isInTransaction else { throw CellEditError.openTransaction }
        // Aunque falle, MySQL pudo haber aplicado una parte.
        defer { forgetSchema(of: target) }
        let request = AlterRequest(
            id: UUID().uuidString,
            target: target,
            statements: statements,
            undo: undo
        )
        try await library.alter(request, on: profile)
    }
}
