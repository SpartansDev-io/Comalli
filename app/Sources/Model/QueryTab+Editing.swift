import Foundation

// MARK: - Celdas

extension QueryTab {
    func editMode(row: Int, column: Int) async throws -> CellEditMode {
        guard let workspace, let page else { throw ConnectionError.NotConnected }
        return try await workspace.editMode(row: row, column: column, of: page)
    }

    func cell(row: Int, column: Int) -> EditedCell? {
        guard let page else { return nil }
        let original = page.rows[row][column]
        return EditedCell(
            row: row,
            column: column,
            name: page.columns[column],
            value: pending.value(row: row, column: column) ?? original
        )
    }

    func edit(_ value: String?, row: Int, column: Int) {
        guard let page, !isRunning else { return }
        pending.set(value, row: row, column: column, original: page.rows[row][column])
    }

    /// Lo que se ejecutará al guardar; vacío en los motores sin SQL.
    func pendingStatements() async throws -> [String] {
        guard let workspace, let page, workspace.profile.engine.dialect != nil else { return [] }
        var statements: [String] = []
        for (row, cells) in pendingRows {
            let editable = try await workspace.editableRow(row, of: page)
            let changes = cells.map { CellValue(column: page.columns[$0.key], value: $0.value) }
            statements.append(try editable.sql(setting: changes))
        }
        for row in pending.deleted.sorted() {
            statements.append(try await workspace.editableRow(row, of: page).deletionSQL())
        }
        return statements
    }

    func savePending() async throws {
        guard let workspace, let page, !pending.isEmpty else { return }
        try await whileRunning {
            if workspace.profile.engine.dialect != nil {
                try await workspace.save(statements: try await pendingStatements(), target: executedTarget)
                pending = PendingEdits()
            } else {
                try await savePendingRows(of: page, in: workspace)
            }
        }
        await reload()
    }

    /// Sin transacciones, cada fila guardada deja de estar pendiente aunque falle
    /// una posterior.
    private func savePendingRows(of page: QueryPage, in workspace: Workspace) async throws {
        for (row, cells) in pendingRows {
            let changes = cells.map { column, value in
                CellChange(column: page.columns[column], previous: page.rows[row][column], value: value)
            }
            try await workspace.save(RowChange(
                id: UUID().uuidString,
                target: executedTarget,
                rowId: page.rowIds[row],
                cells: changes
            ))
            pending.discard(row: row)
        }
        if !pending.deleted.isEmpty {
            try await workspace.delete(DeleteRequest(
                id: UUID().uuidString,
                target: executedTarget,
                rowIds: pending.deleted.sorted().map { page.rowIds[$0] }
            ))
            pending.discardDeletions()
        }
    }

    private var pendingRows: [(row: Int, cells: [(key: Int, value: String?)])] {
        pending.rows.sorted { $0.key < $1.key }.map { row, cells in
            (row, cells.sorted { $0.key < $1.key }.map { ($0.key, $0.value) })
        }
    }
}

// MARK: - Fila completa

extension QueryTab {
    func document(at row: Int) async throws -> OpenDocument {
        guard let workspace, let page else { throw ConnectionError.NotConnected }
        let content = try await workspace.fullRow(rowRequest(at: row, of: page))
        return OpenDocument(row: row, content: content, obstacle: await obstacle(to: content, at: row))
    }

    private func obstacle(to content: RowDocument, at row: Int) async -> String? {
        guard let workspace, let page else { return nil }
        guard pending.isEmpty else { return CellEditError.pendingChanges.localizedDescription }
        guard !workspace.profile.isReadOnly else { return CellEditError.readOnly.localizedDescription }
        guard content.isEditable else {
            return "Solo lectura: está incompleto, es muy grande, binario o de un tipo que no se edita como texto."
        }
        guard workspace.profile.engine.dialect != nil else { return nil }
        do {
            _ = try await workspace.editableRow(row, of: page)
            return nil
        } catch {
            return error.localizedDescription
        }
    }

    /// Envía solo lo que cambió.
    func save(_ edited: String, over document: OpenDocument) async throws {
        guard let workspace, let page else { throw ConnectionError.NotConnected }
        let original = document.content.text
        let edited = document.text.stored(from: edited)
        try await whileRunning {
            guard let index = document.row else {
                return try await insert(edited, over: document, in: workspace)
            }
            if workspace.profile.engine.dialect != nil {
                let row = try await workspace.editableRow(index, of: page)
                if let sql = try row.sql(from: original, to: edited) {
                    try await workspace.save(statements: [sql], target: executedTarget)
                }
            } else {
                try await workspace.save(DocumentChange(
                    id: UUID().uuidString,
                    target: executedTarget,
                    rowId: page.rowIds[index],
                    original: original,
                    edited: edited
                ))
            }
        }
        await reload()
    }
}
