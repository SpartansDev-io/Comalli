import AppKit

/// El menú se arma al abrirlo, con lo que admite la celda bajo el puntero.
extension ResultGrid.Coordinator: NSMenuDelegate {
    func makeMenu() -> NSMenu {
        let menu = NSMenu()
        menu.delegate = self
        menu.autoenablesItems = false
        return menu
    }

    func menuNeedsUpdate(_ menu: NSMenu) {
        menu.removeAllItems()
        guard let actions else { return }
        guard let cell = clickedCell else {
            if !actions.isReadOnly {
                menu.addItem(ActionItem("Agregar fila…", action: actions.rows.insert))
            }
            return
        }
        let groups = [
            editingItems(cell, actions),
            filterItems(cell, actions.rows),
            copyItems(cell, actions.rows),
            rowItems(cell, actions)
        ]
        for (index, group) in groups.filter({ !$0.isEmpty }).enumerated() {
            if index > 0 {
                menu.addItem(.separator())
            }
            group.forEach(menu.addItem)
        }
    }

    private func editingItems(_ cell: GridCell, _ actions: ResultGrid.Actions) -> [NSMenuItem] {
        guard !actions.isReadOnly else { return [] }
        var items = [
            ActionItem("Editar celda") { [weak self] in self?.beginEditing(row: cell.row, column: cell.column) },
            ActionItem("Editar en ventana…") { actions.openEditor(cell.row, cell.column) }
        ]
        if let clear = actions.clear {
            items.append(ActionItem("Poner NULL") { clear(cell.row, cell.column) })
        }
        if pending.value(row: cell.row, column: cell.column) != nil {
            let original = rows[cell.row][cell.column]
            items.append(ActionItem("Descartar cambio") { actions.commit(original, cell.row, cell.column) })
        }
        return items
    }

    private func filterItems(_ cell: GridCell, _ actions: ResultGrid.RowActions) -> [NSMenuItem] {
        var items: [NSMenuItem] = []
        if let reference = actions.reference(cell.column), rows[cell.row][cell.column] != nil {
            items.append(ActionItem("Ir a la fila de \(reference.table)") { actions.follow(cell.row, cell.column) })
        }
        if actions.canFilter(cell.row, cell.column) {
            items.append(ActionItem("Filtrar por este valor") { actions.filter(cell.row, cell.column, false) })
            if actions.canExclude {
                items.append(ActionItem("Excluir este valor") { actions.filter(cell.row, cell.column, true) })
            }
        }
        return items
    }

    private func copyItems(_ cell: GridCell, _ actions: ResultGrid.RowActions) -> [NSMenuItem] {
        let text = value(row: cell.row, column: cell.column) ?? ""
        let formats = NSMenu()
        let selection = selection(around: cell.row)
        for kind in CopyKind.allCases where kind != .insert || actions.canCopyAsInsert {
            formats.addItem(ActionItem(kind.rawValue) { actions.copy(selection, kind) })
        }
        let submenu = NSMenuItem(
            title: selection.count == 1 ? "Copiar fila como" : "Copiar \(selection.count) filas como",
            action: nil,
            keyEquivalent: ""
        )
        submenu.submenu = formats
        return [ActionItem("Copiar celda") { NSPasteboard.general.replace(with: text) }, submenu]
    }

    private func rowItems(_ cell: GridCell, _ actions: ResultGrid.Actions) -> [NSMenuItem] {
        var items = [ActionItem(actions.rowTitle) { actions.openRow(cell.row) }]
        guard !actions.isReadOnly else { return items }
        items.append(ActionItem("Agregar fila…", action: actions.rows.insert))
        if let duplicate = actions.rows.duplicate {
            items.append(ActionItem("Duplicar fila…") { duplicate(cell.row) })
        }
        let selection = selection(around: cell.row)
        let title = if Set(selection).isSubset(of: pending.deleted) {
            "No borrar"
        } else {
            selection.count == 1 ? "Borrar fila" : "Borrar \(selection.count) filas"
        }
        items.append(ActionItem(title) { actions.rows.toggleDeletion(selection) })
        return items
    }

    /// Si se hace clic fuera de la selección, solo cuenta esa fila.
    private func selection(around row: Int) -> IndexSet {
        guard let selected = table?.selectedRowIndexes, selected.contains(row) else { return [row] }
        return selected
    }

    @objc func editClickedCell() {
        guard let cell = clickedCell else { return }
        beginEditing(row: cell.row, column: cell.column)
    }

    private struct GridCell {
        let row: Int
        let column: Int
    }

    private var clickedCell: GridCell? {
        guard let table, rows.indices.contains(table.clickedRow),
              let column = column(at: table.clickedColumn)
        else { return nil }
        return GridCell(row: table.clickedRow, column: column)
    }
}

/// Elemento de menú que ejecuta un bloque.
private final class ActionItem: NSMenuItem {
    private let perform: @MainActor () -> Void

    init(_ title: String, action: @escaping @MainActor () -> Void) {
        perform = action
        super.init(title: title, action: #selector(run), keyEquivalent: "")
        target = self
    }

    @available(*, unavailable)
    required init(coder: NSCoder) {
        fatalError("No se carga desde un archivo")
    }

    @MainActor @objc private func run() {
        perform()
    }
}

extension NSPasteboard {
    func replace(with text: String) {
        clearContents()
        setString(text, forType: .string)
    }
}
