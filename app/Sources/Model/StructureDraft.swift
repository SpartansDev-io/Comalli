import Foundation

/// Cambios a una tabla mientras se escriben.
struct StructureDraft: Equatable {
    struct Column: Identifiable, Equatable {
        let id = UUID()
        let original: ColumnDefinition?
        var name = ""
        var dataType = ""
        var isNullable = true
        var defaultValue = ""
        var isDropped = false

        init(_ original: ColumnDefinition? = nil) {
            self.original = original
            guard let original else { return }
            name = original.name
            dataType = original.dataType
            isNullable = original.isNullable
            defaultValue = original.defaultValue ?? ""
        }

        var edited: ColumnDefinition {
            ColumnDefinition(
                name: name.trimmed,
                dataType: dataType.trimmed,
                isNullable: isNullable,
                defaultValue: defaultValue.trimmed.nilIfEmpty,
                extra: original?.extra ?? ""
            )
        }

        var isIncomplete: Bool {
            !isDropped && (name.trimmed.isEmpty || dataType.trimmed.isEmpty)
        }
    }

    struct Index: Identifiable, Equatable {
        let id = UUID()
        let original: IndexDefinition?
        var name = ""
        /// Separadas por comas.
        var columns = ""
        var isUnique = false
        var isDropped = false

        init(_ original: IndexDefinition? = nil) {
            self.original = original
            guard let original else { return }
            name = original.name
            columns = original.columns.joined(separator: ", ")
            isUnique = original.isUnique
        }

        var isIncomplete: Bool {
            original == nil && (name.trimmed.isEmpty || columns.names.isEmpty)
        }
    }

    struct Key: Identifiable, Equatable {
        static let actions = ["NO ACTION", "RESTRICT", "CASCADE", "SET NULL"]

        let id = UUID()
        let original: ForeignKey?
        var name = ""
        var columns = ""
        /// Con el esquema o la base delante si no son los de esta tabla.
        var table = ""
        var referencedColumns = ""
        var onDelete = "NO ACTION"
        var isDropped = false

        init(_ original: ForeignKey? = nil) {
            self.original = original
            guard let original else { return }
            name = original.name
            columns = original.columns.joined(separator: ", ")
            table = [original.table.schema ?? original.table.database, original.table.name].joined(separator: ".")
            referencedColumns = original.referencedColumns.joined(separator: ", ")
            onDelete = original.onDelete
        }

        var isIncomplete: Bool {
            original == nil && (name.trimmed.isEmpty || table.trimmed.isEmpty || columns.names.isEmpty
                || columns.names.count != referencedColumns.names.count)
        }

        func definition(from path: TablePath) -> ForeignKey {
            let parts = table.trimmed.split(separator: ".", maxSplits: 1).map(String.init)
            let container = parts.count > 1 ? parts[0] : nil
            let isPostgres = path.schema != nil
            return ForeignKey(
                name: name.trimmed,
                columns: columns.names,
                table: TablePath(
                    database: isPostgres ? path.database : container ?? path.database,
                    schema: isPostgres ? container ?? path.schema : nil,
                    name: parts.last ?? ""
                ),
                referencedColumns: referencedColumns.names,
                onDelete: onDelete
            )
        }
    }

    let path: TablePath
    var name: String
    var columns: [Column]
    var indexes: [Index]
    var keys: [Key]

    init(_ structure: TableStructure, of path: TablePath) {
        self.path = path
        name = path.name
        columns = structure.columns.map { Column($0) }
        indexes = structure.indexes.map { Index($0) }
        keys = structure.foreignKeys.map { Key($0) }
    }

    /// Primero se quita y luego se añade, para poder reemplazar un índice por otro
    /// con el mismo nombre.
    var changes: [TableChange] {
        dropped + columns.compactMap(change) + addedIndexes + addedKeys
            + (name.trimmed == path.name ? [] : [.rename(name: name.trimmed)])
    }

    var isIncomplete: Bool {
        name.trimmed.isEmpty || columns.contains(where: \.isIncomplete)
            || indexes.contains(where: \.isIncomplete) || keys.contains(where: \.isIncomplete)
    }

    var losesData: Bool { columns.contains(where: \.isDropped) }

    private var dropped: [TableChange] {
        let keys = keys.filter(\.isDropped).map { TableChange.dropForeignKey(name: $0.name) }
        let indexes = indexes.filter(\.isDropped).compactMap(\.original).map { TableChange.dropIndex(index: $0) }
        let columns = columns.filter(\.isDropped).compactMap(\.original).map { TableChange.dropColumn(name: $0.name) }
        return keys + indexes + columns
    }

    private var addedIndexes: [TableChange] {
        indexes.filter { $0.original == nil }.map { index in
            .addIndex(index: IndexDefinition(
                name: index.name.trimmed,
                columns: index.columns.names,
                isUnique: index.isUnique,
                isPrimary: false,
                isConstraint: false
            ))
        }
    }

    private var addedKeys: [TableChange] {
        keys.filter { $0.original == nil }.map { .addForeignKey(key: $0.definition(from: path)) }
    }

    private func change(to column: Column) -> TableChange? {
        guard !column.isDropped else { return nil }
        guard let original = column.original else { return .addColumn(column: column.edited) }
        return column.edited == original ? nil : .changeColumn(original: original, edited: column.edited)
    }
}

private extension String {
    var names: [String] {
        split(separator: ",").map { String($0).trimmed }.filter { !$0.isEmpty }
    }
}
