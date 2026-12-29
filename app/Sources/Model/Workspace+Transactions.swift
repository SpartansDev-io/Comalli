import Foundation

extension Workspace {
    /// Ejecuta una operación dentro de la transacción abierta o, si no hay, en una
    /// nueva que se deshace cuando la operación falla.
    ///
    /// - Returns: el resultado y si la transacción es nueva.
    func inTransaction<Value>(
        _ operation: () async throws -> Value
    ) async throws -> (value: Value, isNew: Bool) {
        let isNew = !isInTransaction
        if isNew {
            _ = try await query(
                QueryRequest(id: UUID().uuidString, text: "START TRANSACTION", target: nil, cursor: nil)
            )
        }
        do {
            return (try await operation(), isNew)
        } catch {
            if isNew && isInTransaction {
                try? await endTransaction(commit: false)
            }
            throw error
        }
    }

    func editableCell(in page: QueryPage, row: Int, column: Int) async throws -> EditableCell {
        guard !profile.isReadOnly else { throw CellEditError.readOnly }
        guard let table = page.editable else { throw CellEditError.notATable }
        await loadSchema(of: table.database)
        let columns = schemas[table.database]?.first { $0.name == table.name }?.columns ?? []
        return try EditableCell(
            row: page.rows[row],
            column: column,
            table: table,
            keyColumns: columns.filter(\.isPrimaryKey).map(\.name)
        )
    }
}
