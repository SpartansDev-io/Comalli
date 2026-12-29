import Foundation

// MARK: - Crear y borrar filas

extension QueryTab {
    private static let newKey = """
    {
      "key": "",
      "tipo": "string",
      "valor": "",
      "ttl": null
    }
    """

    /// Abre una fila en blanco con las columnas de la tabla.
    func startInserting() async throws {
        let workspace = try writableWorkspace()
        switch workspace.profile.engine {
        case .mysql, .postgres:
            let blank = blankRowJson(columns: try await columns(in: workspace).map(\.name))
            document = newDocument(blank, baseline: blank)
        case .mongodb:
            document = newDocument("{\n  \n}")
        case .redis:
            document = newDocument(Self.newKey)
        }
    }

    /// Abre una copia sin su clave, que no se puede repetir.
    func startDuplicating(row: Int) async throws {
        let workspace = try writableWorkspace()
        guard let page else { return }
        let content = try await workspace.fullRow(rowRequest(at: row, of: page))
        guard content.isEditable, workspace.profile.engine != .redis else { throw CellEditError.notRepeatable }
        guard let table = page.editable else {
            let copy = try duplicateRowJson(text: content.text, columns: ["_id"], removes: true)
            document = newDocument(copy)
            return
        }
        let keys = try await columns(in: workspace).filter(\.isPrimaryKey).map(\.name)
        document = newDocument(
            try duplicateRowJson(text: content.text, columns: keys, removes: false),
            baseline: blankRowJson(columns: table.columns.map(\.name))
        )
    }

    func insert(_ text: String, over document: OpenDocument, in workspace: Workspace) async throws {
        guard let dialect = workspace.profile.engine.dialect, let table = page?.editable else {
            return try await workspace.insert(
                InsertRequest(id: UUID().uuidString, target: executedTarget, text: text)
            )
        }
        let values = try rowJsonChanges(
            original: document.baseline,
            edited: text,
            jsonColumns: table.columns.filter(\.isJson).map(\.name),
            dialect: dialect
        )
        let sql = insertRowSql(table: table, values: values, dialect: dialect)
        try await workspace.save(statements: [sql], target: executedTarget)
    }

    /// Marca las filas; se borran al guardar.
    func toggleDeletion(of rows: IndexSet) async throws {
        guard let workspace, let page, !rows.isEmpty, !isRunning else { return }
        guard !workspace.profile.isReadOnly else { throw CellEditError.readOnly }
        try workspace.requireOrigin(of: page)
        if workspace.profile.engine.dialect != nil {
            for row in rows {
                _ = try await workspace.editableRow(row, of: page)
            }
        }
        pending.toggleDeletion(of: Set(rows))
    }

    private func newDocument(_ text: String, baseline: String = "") -> OpenDocument {
        OpenDocument(
            row: nil,
            content: RowDocument(text: text, format: .json, isEditable: true),
            obstacle: nil,
            baseline: baseline
        )
    }

    /// Guardar recarga la tabla, así que antes no puede quedar nada pendiente.
    private func writableWorkspace() throws -> Workspace {
        guard let workspace else { throw ConnectionError.NotConnected }
        guard !workspace.profile.isReadOnly else { throw CellEditError.readOnly }
        guard pending.isEmpty else { throw CellEditError.pendingChanges }
        guard hasRows, let page else { throw CellEditError.notATable }
        try workspace.requireOrigin(of: page)
        return workspace
    }

    private func columns(in workspace: Workspace) async throws -> [ColumnInfo] {
        guard let table = page?.editable else { throw CellEditError.notATable }
        await workspace.loadSchema(of: table.database)
        let columns = workspace.columns(of: table)
        guard !columns.isEmpty else { throw CellEditError.notATable }
        return columns
    }
}

// MARK: - Copiar

enum CopyKind: String, CaseIterable, Sendable {
    case json = "JSON"
    case csv = "CSV"
    case markdown = "Markdown"
    case insert = "INSERT"
}

extension QueryTab {
    func text(of selection: IndexSet, as kind: CopyKind) throws -> String {
        guard let page else { return "" }
        let rows = selection.filter(page.rows.indices.contains).map { row in
            page.columns.indices.map { cell(row: row, column: $0)?.value }
        }
        guard rows.joined().allSatisfy({ ($0?.count ?? 0) <= CellEditMode.maximumLength })
        else { throw CellEditError.truncated }
        return copyRows(columns: page.columns, rows: rows, format: try format(for: kind, of: page))
    }

    private func format(for kind: CopyKind, of page: QueryPage) throws -> CopyFormat {
        switch kind {
        case .json: return .json
        case .csv: return .csv
        case .markdown: return .markdown
        case .insert:
            guard let table = page.editable, let dialect = workspace?.profile.engine.dialect
            else { throw CellEditError.notATable }
            return .insert(table: table, dialect: dialect)
        }
    }
}
