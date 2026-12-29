import Foundation

enum CellEditError: LocalizedError, Equatable {
    case readOnly
    case notATable
    case notADocument
    case missingKey
    case binary
    case fixed(String)
    case rowNotUpdated
    case pendingChanges
    case openTransaction
    case truncated
    case notRepeatable

    var errorDescription: String? {
        switch self {
        case .readOnly:
            "Esta conexión es de solo lectura."
        case .notATable:
            "Solo se pueden editar resultados cuyas columnas salen de una única tabla."
        case .notADocument:
            "El resultado de un aggregate no se puede editar: no son los documentos de la colección."
        case .missingKey:
            "Incluye en la consulta toda la clave primaria: sin ella no se puede identificar la fila."
        case .binary:
            "Los valores binarios no se pueden editar como texto."
        case .fixed(let column):
            "«\(column)» no se puede cambiar."
        case .rowNotUpdated:
            "No se cambió ninguna fila. Puede que ya no exista o que ya tuviera ese valor."
        case .pendingChanges:
            "Guarda o descarta primero los cambios de la tabla."
        case .openTransaction:
            "Hay una transacción abierta: confírmala o deshazla antes de cambiar la estructura."
        case .truncated:
            "Hay celdas recortadas por su tamaño: así se perdería parte del dato."
        case .notRepeatable:
            "Tiene valores binarios o demasiado grandes y no se puede duplicar desde aquí."
        }
    }
}

/// Dónde conviene editar una celda.
enum CellEditMode: Equatable {
    case inline
    /// Un texto con saltos de línea o una estructura no cabe en la celda.
    case window
    /// La celda no muestra todo el valor: hay que abrir la fila completa.
    case document

    /// El núcleo recorta las celdas a partir de este tamaño.
    static let maximumLength = 2_000
    private static let maximumInlineLength = 200

    init(value: String?) {
        let value = value ?? ""
        if value.count > Self.maximumLength {
            self = .document
        } else if value.count > Self.maximumInlineLength || value.contains(where: \.isNewline)
            || value.hasPrefix("{") || value.hasPrefix("[") {
            self = .window
        } else {
            self = .inline
        }
    }
}

struct EditedCell: Identifiable, Equatable {
    let row: Int
    let column: Int
    let name: String
    let value: String?

    var id: [Int] { [row, column] }
}

/// Celdas cambiadas que aún no se guardan, por fila y columna del resultado.
struct PendingEdits: Equatable {
    private(set) var rows: [Int: [Int: String?]] = [:]

    private(set) var deleted: Set<Int> = []

    var isEmpty: Bool { rows.isEmpty && deleted.isEmpty }
    var cellCount: Int { rows.values.reduce(0) { $0 + $1.count } }

    /// Nada, si la celda no cambió; `.some(nil)`, si pasó a NULL.
    func value(row: Int, column: Int) -> String?? {
        rows[row]?[column]
    }

    /// Volver al valor original quita el cambio.
    mutating func set(_ value: String?, row: Int, column: Int, original: String?) {
        var cells = rows[row] ?? [:]
        if value == original {
            cells.removeValue(forKey: column)
        } else {
            cells.updateValue(value, forKey: column)
        }
        rows[row] = cells.isEmpty ? nil : cells
        deleted.remove(row)
    }

    /// Si ya estaban todas marcadas, las desmarca.
    mutating func toggleDeletion(of selection: Set<Int>) {
        guard !selection.isSubset(of: deleted) else { return deleted.subtract(selection) }
        deleted.formUnion(selection)
        selection.forEach { rows[$0] = nil }
    }

    mutating func discardDeletions() {
        deleted = []
    }

    mutating func discard(row: Int) {
        rows[row] = nil
    }
}

/// Fila de una tabla SQL lista para editar: ya se sabe cuál es.
struct EditableRow: Equatable, Sendable {
    private let table: EditableTable
    private let dialect: SqlDialect
    private let key: [CellValue]

    /// - Parameter keyColumns: la clave primaria completa de la tabla. El
    ///   resultado no dice si le falta alguna columna.
    init(
        cells: [String?],
        table: EditableTable,
        keyColumns: [String],
        dialect: SqlDialect
    ) throws {
        let key = zip(table.columns, cells).filter { $0.0.isPrimaryKey }
        guard !keyColumns.isEmpty, Set(key.map(\.0.name)) == Set(keyColumns),
              key.allSatisfy({ !$0.0.isBinary && ($0.1?.count ?? .max) <= CellEditMode.maximumLength })
        else { throw CellEditError.missingKey }
        self.table = table
        self.dialect = dialect
        self.key = key.map { CellValue(column: $0.0.name, value: $0.1) }
    }

    func deletionSQL() -> String {
        deleteRowSql(table: table, key: key, dialect: dialect)
    }

    func sql(setting changes: [CellValue]) throws -> String {
        let binary = Set(table.columns.filter(\.isBinary).map(\.name))
        guard !changes.contains(where: { binary.contains($0.column) }) else {
            throw CellEditError.binary
        }
        return updateRowSql(edit: RowEdit(dialect: dialect, table: table, changes: changes, key: key))
    }

    func sql(from original: String, to edited: String) throws -> String? {
        let changes = try rowJsonChanges(
            original: original,
            edited: edited,
            jsonColumns: table.columns.filter(\.isJson).map(\.name),
            dialect: dialect
        )
        return changes.isEmpty ? nil : try sql(setting: changes)
    }
}

/// Fila completa abierta en su ventana.
struct OpenDocument: Identifiable {
    let id = UUID()
    /// Nada si es una fila nueva.
    let row: Int?
    let content: RowDocument
    let text: JSONText
    /// Por qué no se puede editar, si es el caso.
    let obstacle: String?
    /// De una fila nueva en SQL solo se envía lo que no quedó igual que aquí: lo
    /// demás toma su valor por defecto.
    let baseline: String

    init(row: Int?, content: RowDocument, obstacle: String?, baseline: String = "") {
        self.row = row
        self.content = content
        self.obstacle = obstacle
        self.baseline = baseline
        text = JSONText(content.text)
    }

    var isNew: Bool { row == nil }
    var isJSON: Bool { content.format == .json }
}
