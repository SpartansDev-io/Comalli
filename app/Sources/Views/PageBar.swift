import SwiftUI

/// Página, avisos y acciones sobre el resultado.
struct PageBar: View {
    let tab: QueryTab
    let export: () -> Void

    var body: some View {
        HStack {
            if let page = tab.page, page.affectedRows == nil {
                Text("Página \(tab.pageNumber), \(rowCount(page)), \(formattedElapsed)")
                    .foregroundStyle(.secondary)
                    .monospacedDigit()
            }
            if let notice = tab.notice {
                Text(notice)
            }
            Spacer()
            Button("Recargar", systemImage: "arrow.clockwise") {
                Task { await tab.refresh() }
            }
            .disabled(tab.isRunning || !tab.hasRows)
            .help("Recargar (⌘R)")
            Button("Filtrar", systemImage: "line.3.horizontal.decrease") { tab.isFiltering.toggle() }
                .disabled(tab.isRunning || tab.filterableColumns.isEmpty)
                .help("Filtrar (⌘F en la tabla o ⇧⌘L)")
            Button("Exportar todo a CSV", systemImage: "square.and.arrow.up", action: export)
                .disabled(tab.isRunning || !tab.canReadAgain)
                .help("Exportar todo el resultado a CSV")
            Button("Página anterior", systemImage: "chevron.left") {
                Task { await tab.showPreviousPage() }
            }
            .disabled(tab.isRunning || !tab.hasPreviousPage)
            Button("Página siguiente", systemImage: "chevron.right") {
                Task { await tab.showNextPage() }
            }
            .disabled(tab.isRunning || !tab.hasNextPage)
        }
        .labelStyle(.iconOnly)
        .buttonStyle(.borderless)
        .font(.callout)
        .padding(8)
    }

    private func rowCount(_ page: QueryPage) -> String {
        page.rows.count == 1 ? "1 fila" : "\(page.rows.count) filas"
    }

    private var formattedElapsed: String {
        tab.elapsed.formatted(.units(allowed: [.seconds, .milliseconds], width: .narrow))
    }
}
