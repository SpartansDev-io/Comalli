import Foundation

extension Workspace {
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
