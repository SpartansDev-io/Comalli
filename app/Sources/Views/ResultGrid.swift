import AppKit
import SwiftUI

/// Tabla de AppKit porque reutiliza celdas y admite columnas dinámicas.
struct ResultGrid: NSViewRepresentable {
    let page: QueryPage
    let revision: Int
    /// Al recargar las mismas filas se conserva el desplazamiento.
    let position: Int
    let actions: Actions

    struct Actions {
        /// Nada, si el motor no permite la acción.
        let edit: ((_ row: Int, _ column: Int) -> Void)?
        let showJSON: ((_ row: Int) -> Void)?
    }

    func makeNSView(context: Context) -> NSScrollView {
        let table = CopyableTableView()
        table.usesAlternatingRowBackgroundColors = true
        table.allowsMultipleSelection = true
        table.columnAutoresizingStyle = .noColumnAutoresizing
        table.gridStyleMask = .solidVerticalGridLineMask
        table.rowHeight = 20
        table.style = .fullWidth
        table.dataSource = context.coordinator
        table.delegate = context.coordinator
        table.target = context.coordinator
        table.doubleAction = #selector(Coordinator.editClickedCell)
        table.menu = context.coordinator.makeMenu()
        table.selectedText = { [weak coordinator = context.coordinator] rows in
            coordinator?.tabSeparated(rows) ?? ""
        }

        let scrollView = NSScrollView()
        scrollView.documentView = table
        scrollView.hasVerticalScroller = true
        scrollView.hasHorizontalScroller = true
        return scrollView
    }

    func updateNSView(_ scrollView: NSScrollView, context: Context) {
        guard let table = scrollView.documentView as? NSTableView else { return }
        context.coordinator.actions = actions
        context.coordinator.show(page, revision: revision, position: position, in: table)
    }

    func makeCoordinator() -> Coordinator {
        Coordinator()
    }

    @MainActor
    final class Coordinator: NSObject, NSTableViewDataSource, NSTableViewDelegate, NSMenuItemValidation {
        private static let cellIdentifier = NSUserInterfaceItemIdentifier("cell")
        private static let columnWidth: CGFloat = 160

        private var columns: [String] = []
        private var rows: [[String?]] = []
        private var revision: Int?
        private var position: Int?
        private weak var table: NSTableView?
        var actions: Actions?

        func show(_ page: QueryPage, revision: Int, position: Int, in table: NSTableView) {
            guard revision != self.revision else { return }
            self.revision = revision
            self.table = table
            if columns != page.columns {
                // Al cambiar columnas la tabla pide celdas de las filas que conoce;
                // con la página nueva a medias, esas filas podrían no existir.
                rows = []
                table.reloadData()
                columns = page.columns
                rebuildColumns(of: table)
            }
            rows = page.rows
            table.reloadData()
            if position != self.position {
                self.position = position
                table.scrollRowToVisible(0)
            }
        }

        func makeMenu() -> NSMenu {
            let menu = NSMenu()
            for (title, action) in [
                ("Editar celda…", #selector(editClickedCell)),
                ("Copiar celda", #selector(copyClickedCell)),
                ("Ver fila como JSON", #selector(showClickedRow))
            ] {
                menu.addItem(withTitle: title, action: action, keyEquivalent: "").target = self
            }
            return menu
        }

        func validateMenuItem(_ menuItem: NSMenuItem) -> Bool {
            guard clickedCell != nil else { return false }
            return switch menuItem.action {
            case #selector(editClickedCell): actions?.edit != nil
            case #selector(showClickedRow): actions?.showJSON != nil
            default: true
            }
        }

        @objc private func copyClickedCell() {
            guard let cell = clickedCell else { return }
            NSPasteboard.general.clearContents()
            NSPasteboard.general.setString(rows[cell.row][cell.column] ?? "", forType: .string)
        }

        @objc private func showClickedRow() {
            guard let cell = clickedCell else { return }
            actions?.showJSON?(cell.row)
        }

        @objc func editClickedCell() {
            guard let cell = clickedCell else { return }
            actions?.edit?(cell.row, cell.column)
        }

        private var clickedCell: (row: Int, column: Int)? {
            guard let table, rows.indices.contains(table.clickedRow),
                  table.tableColumns.indices.contains(table.clickedColumn),
                  let column = Int(table.tableColumns[table.clickedColumn].identifier.rawValue)
            else { return nil }
            return (table.clickedRow, column)
        }

        func tabSeparated(_ selection: IndexSet) -> String {
            selection
                .map { rows[$0].map { $0 ?? "NULL" }.joined(separator: "\t") }
                .joined(separator: "\n")
        }

        func numberOfRows(in tableView: NSTableView) -> Int {
            rows.count
        }

        func tableView(
            _ tableView: NSTableView,
            viewFor tableColumn: NSTableColumn?,
            row: Int
        ) -> NSView? {
            guard let tableColumn, let column = Int(tableColumn.identifier.rawValue),
                  rows.indices.contains(row), rows[row].indices.contains(column)
            else { return nil }
            let recycled = tableView.makeView(withIdentifier: Self.cellIdentifier, owner: nil)
            let cell = recycled as? NSTextField ?? makeCell()
            let value = rows[row][column]
            cell.stringValue = value ?? "NULL"
            cell.textColor = value == nil ? .tertiaryLabelColor : .labelColor
            cell.toolTip = value
            return cell
        }

        /// El índice identifica la columna porque los nombres se pueden repetir.
        private func rebuildColumns(of table: NSTableView) {
            table.tableColumns.forEach(table.removeTableColumn)
            for (index, name) in columns.enumerated() {
                let column = NSTableColumn(identifier: .init(String(index)))
                column.title = name
                column.width = Self.columnWidth
                table.addTableColumn(column)
            }
        }

        private func makeCell() -> NSTextField {
            let cell = NSTextField(labelWithString: "")
            cell.identifier = Self.cellIdentifier
            cell.font = .monospacedSystemFont(ofSize: NSFont.smallSystemFontSize, weight: .regular)
            cell.lineBreakMode = .byTruncatingTail
            cell.usesSingleLineMode = true
            return cell
        }
    }
}

final class CopyableTableView: NSTableView {
    var selectedText: ((IndexSet) -> String)?

    @objc func copy(_ sender: Any?) {
        guard let selectedText, !selectedRowIndexes.isEmpty else { return }
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(selectedText(selectedRowIndexes), forType: .string)
    }
}
