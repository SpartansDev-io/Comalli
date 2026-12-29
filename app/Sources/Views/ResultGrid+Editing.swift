import AppKit

/// Escribir en la propia tabla: Intro acepta, Esc cancela y Tab pasa a la celda
/// siguiente. Cada letra queda pendiente al momento, para que guardar, ejecutar o
/// salir con la celda abierta no la pierdan; nada llega al servidor hasta guardar.
extension ResultGrid.Coordinator: NSTextFieldDelegate {
    func beginEditing(row: Int, column: Int) {
        guard let actions, let table else { return }
        let shown = table.tableColumns.count
        Task {
            guard await actions.canEditInline(row, column), table.tableColumns.count == shown,
                  rows.indices.contains(row), columns.indices.contains(column)
            else { return }
            openField(row: row, column: column, in: table)
        }
    }

    func perform(_ key: GridKey) -> Bool {
        guard let table, let rows = actions?.rows else { return false }
        let selection = table.selectedRowIndexes
        switch key {
        case .filter: rows.showFilters()
        case .previousPage: rows.turnPage(false)
        case .nextPage: rows.turnPage(true)
        case .delete where !selection.isEmpty: rows.toggleDeletion(selection)
        case .edit where selection.count == 1: editSelectedRow()
        case .viewRow where selection.count == 1: actions?.openRow(table.selectedRow)
        case .delete, .edit, .viewRow: return false
        }
        return true
    }

    /// Empieza por la primera columna que se ve.
    private func editSelectedRow() {
        guard let table, let column = column(at: max(table.column(at: table.visibleRect.origin), 0))
        else { return }
        beginEditing(row: table.selectedRow, column: column)
    }

    private func openField(row: Int, column: Int, in table: NSTableView) {
        let index = table.column(withIdentifier: .init(String(column)))
        table.scrollRowToVisible(row)
        table.scrollColumnToVisible(index)
        guard let cell = table.view(atColumn: index, row: row, makeIfNecessary: true) as? NSTextField
        else { return }
        let initial = value(row: row, column: column)
        editing = ResultGrid.OpenField(cell: cell, row: row, column: column, initial: initial, staged: initial)
        cell.stringValue = initial ?? ""
        cell.placeholderString = initial == nil ? "NULL" : nil
        cell.textColor = .labelColor
        cell.backgroundColor = .textBackgroundColor
        cell.drawsBackground = true
        cell.isEditable = true
        cell.delegate = self
        table.window?.makeFirstResponder(cell)
        // Las comillas tipográficas cambiarían el dato.
        let editor = cell.currentEditor() as? NSTextView
        editor?.isAutomaticQuoteSubstitutionEnabled = false
        editor?.isAutomaticDashSubstitutionEnabled = false
        editor?.isAutomaticTextReplacementEnabled = false
    }

    /// Deja la celda como una etiqueta, porque la tabla la reutiliza. Olvidarla
    /// antes evita aceptar el texto al quitarle el teclado.
    func closeField(keepsKeyboard: Bool = true) {
        guard let field = editing else { return }
        let cell = field.cell
        editing = nil
        cell.delegate = nil
        if keepsKeyboard && cell.currentEditor() != nil {
            table?.window?.makeFirstResponder(table)
        }
        cell.isEditable = false
        cell.isSelectable = false
        cell.placeholderString = nil
        fill(cell, row: field.row, column: field.column)
    }

    @discardableResult
    private func acceptField(keepsKeyboard: Bool = true) -> ResultGrid.OpenField? {
        guard let field = editing else { return nil }
        stage(field.cell.stringValue)
        closeField(keepsKeyboard: keepsKeyboard)
        return field
    }

    private func stage(_ text: String?) {
        guard let field = editing else { return }
        // Una celda NULL que queda vacía sigue siendo NULL.
        let value = text?.isEmpty == true && field.initial == nil ? nil : text
        guard value != field.staged else { return }
        editing?.staged = value
        actions?.commit(value, field.row, field.column)
    }

    func controlTextDidChange(_ notification: Notification) {
        stage(editing?.cell.stringValue)
    }

    func control(_ control: NSControl, textView: NSTextView, doCommandBy selector: Selector) -> Bool {
        switch selector {
        case #selector(NSResponder.insertNewline):
            acceptField()
        case #selector(NSResponder.cancelOperation):
            stage(editing?.initial)
            closeField()
        case #selector(NSResponder.insertTab):
            moveField(by: 1)
        case #selector(NSResponder.insertBacktab):
            moveField(by: -1)
        default:
            return false
        }
        return true
    }

    /// Un clic en otra parte acepta lo escrito y se queda con el teclado.
    func controlTextDidEndEditing(_ notification: Notification) {
        acceptField(keepsKeyboard: false)
    }

    private func moveField(by offset: Int) {
        guard let field = acceptField(), let table else { return }
        let index = table.column(withIdentifier: .init(String(field.column))) + offset
        if let next = self.column(at: index) {
            beginEditing(row: field.row, column: next)
        }
    }
}
