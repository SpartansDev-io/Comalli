import AppKit

/// Lista flotante bajo el cursor. No toma el foco: el editor sigue recibiendo el
/// teclado y le pide moverse o aceptar.
@MainActor
final class SuggestionPanel: NSObject, NSTableViewDataSource, NSTableViewDelegate {
    private static let width: CGFloat = 340
    private static let rowHeight: CGFloat = 20
    private static let visibleRows = 8
    private static let cellIdentifier = NSUserInterfaceItemIdentifier("suggestion")

    private(set) var wasNavigated = false
    private var list: CompletionList?
    private let table = NSTableView()
    private lazy var panel = makePanel()

    var isVisible: Bool { list != nil }

    var selected: (completion: Completion, range: NSRange)? {
        guard let list, list.items.indices.contains(table.selectedRow) else { return nil }
        return (list.items[table.selectedRow], list.range)
    }

    func show(_ list: CompletionList, below anchor: NSRect, in window: NSWindow) {
        // Crear el panel configura la tabla: debe ocurrir antes de recargarla.
        let panel = panel
        self.list = list
        wasNavigated = false
        table.reloadData()
        select(row: 0)
        let height = CGFloat(min(list.items.count, Self.visibleRows)) * Self.rowHeight
        let origin = NSPoint(x: anchor.minX, y: anchor.minY - height - 4)
        panel.setFrame(
            NSRect(origin: origin, size: NSSize(width: Self.width, height: height)),
            display: true
        )
        if panel.parent == nil {
            window.addChildWindow(panel, ordered: .above)
        }
    }

    func hide() {
        guard isVisible else { return }
        list = nil
        panel.parent?.removeChildWindow(panel)
        panel.orderOut(nil)
    }

    func moveSelection(by offset: Int) {
        wasNavigated = true
        select(row: min(max(table.selectedRow + offset, 0), table.numberOfRows - 1))
    }

    func numberOfRows(in tableView: NSTableView) -> Int {
        list?.items.count ?? 0
    }

    func tableView(
        _ tableView: NSTableView,
        viewFor tableColumn: NSTableColumn?,
        row: Int
    ) -> NSView? {
        guard let item = list?.items[row] else { return nil }
        let recycled = tableView.makeView(withIdentifier: Self.cellIdentifier, owner: nil)
        let cell = recycled as? NSTextField ?? NSTextField(labelWithString: "")
        cell.identifier = Self.cellIdentifier
        cell.lineBreakMode = .byTruncatingTail
        cell.attributedStringValue = label(for: item)
        return cell
    }

    private func label(for item: Completion) -> NSAttributedString {
        let size = NSFont.smallSystemFontSize
        let label = NSMutableAttributedString(
            string: item.text,
            attributes: [.font: NSFont.monospacedSystemFont(ofSize: size, weight: .medium)]
        )
        label.append(NSAttributedString(
            string: "  \(item.detail)",
            attributes: [
                .font: NSFont.systemFont(ofSize: size),
                .foregroundColor: NSColor.secondaryLabelColor
            ]
        ))
        return label
    }

    private func select(row: Int) {
        table.selectRowIndexes(IndexSet(integer: row), byExtendingSelection: false)
        table.scrollRowToVisible(row)
    }

    private func makePanel() -> NSPanel {
        let column = NSTableColumn(identifier: Self.cellIdentifier)
        column.width = Self.width
        table.addTableColumn(column)
        table.headerView = nil
        table.rowHeight = Self.rowHeight
        table.intercellSpacing = .zero
        table.style = .fullWidth
        table.dataSource = self
        table.delegate = self

        let scrollView = NSScrollView()
        scrollView.documentView = table
        scrollView.hasVerticalScroller = true

        let panel = NSPanel(
            contentRect: .zero,
            styleMask: [.borderless, .nonactivatingPanel],
            backing: .buffered,
            defer: true
        )
        panel.contentView = scrollView
        panel.hasShadow = true
        panel.isReleasedWhenClosed = false
        return panel
    }
}
