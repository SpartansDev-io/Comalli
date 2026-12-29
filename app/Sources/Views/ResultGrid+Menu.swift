import AppKit

extension ResultGrid.Coordinator: NSMenuItemValidation, NSMenuDelegate {
    func makeMenu() -> NSMenu {
        let menu = NSMenu()
        menu.delegate = self
        for (title, action) in [
            ("Editar celda", #selector(editClickedCell)),
            ("Editar en ventana…", #selector(openEditorForClickedCell)),
            ("Poner NULL", #selector(clearClickedCell)),
            ("Descartar cambio", #selector(revertClickedCell))
        ] {
            menu.addItem(withTitle: title, action: action, keyEquivalent: "").target = self
        }
        menu.addItem(.separator())
        menu.addItem(withTitle: "Copiar celda", action: #selector(copyClickedCell), keyEquivalent: "").target = self
        menu.addItem(withTitle: "", action: #selector(openClickedRow), keyEquivalent: "").target = self
        return menu
    }

    func menuNeedsUpdate(_ menu: NSMenu) {
        menu.items.last?.title = actions?.rowTitle ?? ""
    }

    func validateMenuItem(_ menuItem: NSMenuItem) -> Bool {
        guard let actions, let cell = clickedCell else { return false }
        return switch menuItem.action {
        case #selector(editClickedCell), #selector(openEditorForClickedCell): !actions.isReadOnly
        case #selector(clearClickedCell): !actions.isReadOnly && actions.clear != nil
        case #selector(revertClickedCell): pending.value(row: cell.row, column: cell.column) != nil
        default: true
        }
    }

    @objc func editClickedCell() {
        guard let cell = clickedCell else { return }
        beginEditing(row: cell.row, column: cell.column)
    }

    @objc private func openEditorForClickedCell() {
        guard let cell = clickedCell else { return }
        actions?.openEditor(cell.row, cell.column)
    }

    @objc private func clearClickedCell() {
        guard let cell = clickedCell else { return }
        actions?.clear?(cell.row, cell.column)
    }

    @objc private func revertClickedCell() {
        guard let cell = clickedCell else { return }
        actions?.commit(rows[cell.row][cell.column], cell.row, cell.column)
    }

    @objc private func copyClickedCell() {
        guard let cell = clickedCell else { return }
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(value(row: cell.row, column: cell.column) ?? "", forType: .string)
    }

    @objc private func openClickedRow() {
        guard let cell = clickedCell else { return }
        actions?.openRow(cell.row)
    }

    private var clickedCell: (row: Int, column: Int)? {
        guard let table, rows.indices.contains(table.clickedRow),
              let column = column(at: table.clickedColumn)
        else { return nil }
        return (table.clickedRow, column)
    }
}
