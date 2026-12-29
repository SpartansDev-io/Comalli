import Foundation

extension Workspace {
    func editableCell(in page: QueryPage, row: Int, column: Int) async throws -> EditableCell {
        guard !profile.isReadOnly else { throw CellEditError.readOnly }
        guard let table = page.editable, let dialect = profile.engine.dialect else { throw CellEditError.notATable }
        await loadSchema(of: table.database)
        let columns = schemas[table.database]?
            .first { $0.name == table.name && $0.schema == table.schema }?.columns ?? []
        return try EditableCell(
            row: page.rows[row],
            column: column,
            table: table,
            keyColumns: columns.filter(\.isPrimaryKey).map(\.name),
            dialect: dialect
        )
    }
}
