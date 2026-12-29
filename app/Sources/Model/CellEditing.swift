import Foundation

enum CellEditError: LocalizedError, Equatable {
    case readOnly
    case notATable
    case missingKey
    case binary
    case tooLong
    case rowNotUpdated

    var errorDescription: String? {
        switch self {
        case .readOnly:
            "Esta conexión es de solo lectura."
        case .notATable:
            "Solo se pueden editar resultados cuyas columnas salen de una única tabla."
        case .missingKey:
            "Incluye en la consulta toda la clave primaria: sin ella no se puede identificar la fila."
        case .binary:
            "Los valores binarios no se pueden editar como texto."
        case .tooLong:
            "El valor se muestra recortado; editarlo aquí perdería el resto."
        case .rowNotUpdated:
            "No se cambió ninguna fila. Puede que ya no exista o que ya tuviera ese valor."
        }
    }
}

/// Celda lista para editar: ya se sabe qué fila de qué tabla es.
struct EditableCell: Identifiable, Equatable, Sendable {
    /// El núcleo recorta las celdas a partir de este tamaño.
    private static let maximumLength = 2_000

    let id = UUID()
    let column: String
    let value: String?
    private let table: EditableTable
    private let dialect: SqlDialect
    private let key: [CellValue]

    /// - Parameter keyColumns: la clave primaria completa de la tabla. El
    ///   resultado no dice si le falta alguna columna.
    init(
        row: [String?],
        column index: Int,
        table: EditableTable,
        keyColumns: [String],
        dialect: SqlDialect
    ) throws {
        let column = table.columns[index]
        guard !column.isBinary else { throw CellEditError.binary }
        guard (row[index]?.count ?? 0) <= Self.maximumLength else { throw CellEditError.tooLong }

        let key = zip(table.columns, row).filter { $0.0.isPrimaryKey }
        guard !keyColumns.isEmpty, Set(key.map(\.0.name)) == Set(keyColumns),
              key.allSatisfy({ !$0.0.isBinary && ($0.1?.count ?? .max) <= Self.maximumLength })
        else { throw CellEditError.missingKey }

        self.column = column.name
        self.table = table
        self.dialect = dialect
        self.key = key.map { CellValue(column: $0.0.name, value: $0.1) }
        value = row[index]
    }

    func sql(settingTo newValue: String?) -> String {
        updateCellSql(edit: CellEdit(
            dialect: dialect,
            table: table,
            change: CellValue(column: column, value: newValue),
            key: key
        ))
    }
}
