import AppKit
import SwiftUI

/// Tabla de AppKit porque reutiliza celdas y admite columnas dinámicas.
struct ResultGrid: NSViewRepresentable {
    let page: QueryPage
    let revision: Int
    /// Al recargar las mismas filas se conserva el desplazamiento.
    let position: Int
    let pending: PendingEdits
    let actions: Actions

    struct Actions {
        /// Cierto si la celda se puede escribir ahí mismo. Si no, quien responde
        /// abre otro editor o explica por qué.
        let canEditInline: @MainActor (_ row: Int, _ column: Int) async -> Bool
        let commit: @MainActor (_ value: String?, _ row: Int, _ column: Int) -> Void
        let openEditor: @MainActor (_ row: Int, _ column: Int) -> Void
        let openRow: @MainActor (_ row: Int) -> Void
        let rowTitle: String
        /// Nada en Redis, que no tiene valores nulos.
        let clear: (@MainActor (_ row: Int, _ column: Int) -> Void)?
        let isReadOnly: Bool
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
        table.editSelectedRow = { [weak coordinator = context.coordinator] in
            coordinator?.editSelectedRow()
        }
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
        context.coordinator.show(pending)
    }

    func makeCoordinator() -> Coordinator {
        Coordinator()
    }

    struct OpenField {
        let cell: NSTextField
        let row: Int
        let column: Int
        /// Lo que tenía al abrirla, para volver con Esc.
        let initial: String?
        /// Lo último que se dejó pendiente.
        var staged: String?
    }

    @MainActor
    final class Coordinator: NSObject, NSTableViewDataSource, NSTableViewDelegate {
        private static let cellIdentifier = NSUserInterfaceItemIdentifier("cell")
        private static let columnWidth: CGFloat = 160

        private(set) var columns: [String] = []
        private(set) var rows: [[String?]] = []
        private(set) var pending = PendingEdits()
        private var revision: Int?
        private var position: Int?
        private(set) weak var table: NSTableView?
        var actions: Actions?
        /// La celda donde se está escribiendo.
        var editing: OpenField?

        func show(_ page: QueryPage, revision: Int, position: Int, in table: NSTableView) {
            guard revision != self.revision else { return }
            closeField()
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

        /// Repinta sin recargar: recargar cerraría la celda que se está editando.
        func show(_ pending: PendingEdits) {
            guard pending != self.pending else { return }
            self.pending = pending
            table?.enumerateAvailableRowViews { rowView, row in
                for index in 0..<rowView.numberOfColumns {
                    guard let cell = rowView.view(atColumn: index) as? NSTextField, cell !== editing?.cell,
                          let column = self.column(at: index)
                    else { continue }
                    fill(cell, row: row, column: column)
                }
            }
        }

        /// El índice de los datos: las columnas se pueden reordenar en la tabla.
        func column(at index: Int) -> Int? {
            guard let table, table.tableColumns.indices.contains(index) else { return nil }
            return Int(table.tableColumns[index].identifier.rawValue)
        }

        func value(row: Int, column: Int) -> String? {
            pending.value(row: row, column: column) ?? rows[row][column]
        }

        func tabSeparated(_ selection: IndexSet) -> String {
            selection
                .map { row in
                    columns.indices.map { value(row: row, column: $0) ?? "NULL" }.joined(separator: "\t")
                 }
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
            fill(cell, row: row, column: column)
            return cell
        }

        func fill(_ cell: NSTextField, row: Int, column: Int) {
            guard rows.indices.contains(row), rows[row].indices.contains(column) else { return }
            let value = value(row: row, column: column)
            let isChanged = pending.value(row: row, column: column) != nil
            cell.stringValue = value ?? "NULL"
            cell.textColor = value == nil ? .tertiaryLabelColor : .labelColor
            cell.toolTip = isChanged ? "Antes: \(rows[row][column] ?? "NULL")" : value
            cell.drawsBackground = isChanged
            cell.backgroundColor = .systemYellow.withAlphaComponent(0.35)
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
    var editSelectedRow: (() -> Void)?

    /// Intro edita la fila elegida, como el doble clic.
    override func keyDown(with event: NSEvent) {
        if event.charactersIgnoringModifiers == "\r", selectedRowIndexes.count == 1 {
            editSelectedRow?()
        } else {
            super.keyDown(with: event)
        }
    }

    @objc func copy(_ sender: Any?) {
        guard let selectedText, !selectedRowIndexes.isEmpty else { return }
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(selectedText(selectedRowIndexes), forType: .string)
    }
}
