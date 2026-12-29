import AppKit

/// Escribir en la propia tabla: Intro acepta, Esc cancela y Tab pasa a la celda
/// siguiente. Nada llega al servidor hasta guardar.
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

    /// Empieza por la primera columna que se ve.
    func editSelectedRow() {
        guard let table, let column = column(at: max(table.column(at: table.visibleRect.origin), 0))
        else { return }
        beginEditing(row: table.selectedRow, column: column)
    }

    func cancelEditing() {
        closeField()
    }

    private func openField(row: Int, column: Int, in table: NSTableView) {
        let index = table.column(withIdentifier: .init(String(column)))
        table.scrollRowToVisible(row)
        table.scrollColumnToVisible(index)
        guard let cell = table.view(atColumn: index, row: row, makeIfNecessary: true) as? NSTextField
        else { return }
        editing = ResultGrid.OpenField(cell: cell, row: row, column: column)
        cell.stringValue = value(row: row, column: column) ?? ""
        cell.placeholderString = value(row: row, column: column) == nil ? "NULL" : nil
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
    private func closeField(keepsKeyboard: Bool = true) {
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
        let text = field.cell.stringValue
        let previous = value(row: field.row, column: field.column)
        closeField(keepsKeyboard: keepsKeyboard)
        // Una celda NULL donde no se escribió nada sigue siendo NULL.
        if text != previous ?? "" {
            actions?.commit(text, field.row, field.column)
        }
        return field
    }

    func control(_ control: NSControl, textView: NSTextView, doCommandBy selector: Selector) -> Bool {
        switch selector {
        case #selector(NSResponder.insertNewline):
            acceptField()
        case #selector(NSResponder.cancelOperation):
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
