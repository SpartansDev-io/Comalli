import Foundation

extension Workspace {
    func editableRow(_ index: Int, of page: QueryPage) async throws -> EditableRow {
        guard !profile.isReadOnly else { throw CellEditError.readOnly }
        guard let table = page.editable, let dialect = profile.engine.dialect else { throw CellEditError.notATable }
        await loadSchema(of: table.database)
        let columns = columns(of: table)
        return try EditableRow(
            cells: page.rows[index],
            table: table,
            keyColumns: columns.filter(\.isPrimaryKey).map(\.name),
            dialect: dialect
        )
    }

    func columns(of table: EditableTable) -> [ColumnInfo] {
        schemas[table.database]?
            .first { $0.name == table.name && $0.schema == table.schema }?.columns ?? []
    }

    /// El resultado de un `aggregate` de MongoDB no son documentos de la colección.
    func requireOrigin(of page: QueryPage) throws {
        guard profile.engine != .mongodb || page.source != nil else { throw CellEditError.notADocument }
    }

    func editMode(row: Int, column: Int, of page: QueryPage) async throws -> CellEditMode {
        guard !profile.isReadOnly else { throw CellEditError.readOnly }
        let name = page.columns[column]
        let value = page.rows[row][column]
        switch profile.engine {
        case .mysql, .postgres:
            _ = try await editableRow(row, of: page)
            guard page.editable?.columns[column].isBinary != true else { throw CellEditError.binary }
        case .mongodb:
            try requireOrigin(of: page)
            guard name != "_id" else { throw CellEditError.fixed(name) }
            // En un filtro de MongoDB, estos nombres significan otra cosa.
            guard !name.contains("."), !name.hasPrefix("$") else { return .document }
        case .redis:
            guard name != "Tipo" else { throw CellEditError.fixed(name) }
            let isWholeText = page.rows[row][1] == "string" && value?.hasSuffix("…") == false
            guard name != "Valor" || isWholeText else { return .document }
        }
        return CellEditMode(value: value)
    }

    /// Las sentencias se guardan todas o ninguna, salvo que ya hubiera una
    /// transacción abierta: ahí decide quien la abrió.
    func save(statements: [String], target: String?) async throws {
        var startedTransaction = false
        do {
            for sql in statements {
                let request = QueryRequest(text: sql, target: target, transaction: .ensure)
                let result = try await query(request)
                startedTransaction = startedTransaction || result.startedTransaction
                guard result.affectedRows == 1 else { throw CellEditError.rowNotUpdated }
            }
        } catch {
            if startedTransaction && isInTransaction {
                try await endTransaction(commit: false)
            }
            throw error
        }
        if startedTransaction {
            try await endTransaction(commit: true)
        }
        statements.forEach { didExecute($0, target: target) }
    }

    func insert(_ request: InsertRequest) async throws {
        guard let library else { throw ConnectionError.NotConnected }
        try await library.insert(request, on: profile)
    }

    func delete(_ request: DeleteRequest) async throws {
        guard let library else { throw ConnectionError.NotConnected }
        try await library.delete(request, on: profile)
    }

    func save(_ change: RowChange) async throws {
        guard let library else { throw ConnectionError.NotConnected }
        try await library.save(change, on: profile)
    }

    func save(_ change: DocumentChange) async throws {
        guard let library else { throw ConnectionError.NotConnected }
        try await library.save(change, on: profile)
    }
}
