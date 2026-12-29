import SwiftUI

/// Elige dónde se consulta. Con cientos de bases, un menú obliga a recorrerlas.
struct TargetPicker: View {
    let workspace: Workspace
    let tab: QueryTab
    @State private var isShown = false

    var body: some View {
        Button {
            isShown = true
        } label: {
            HStack(spacing: 4) {
                Text(tab.target ?? "Elegir")
                Image(systemName: "chevron.up.chevron.down").imageScale(.small)
            }
        }
        .help("Dónde se ejecuta esta pestaña")
        .accessibilityLabel("Consultar en \(tab.target ?? "ninguna base")")
        .popover(isPresented: $isShown) {
            CommandPalette(
                prompt: workspace.profile.engine == .mongodb ? "Buscar colección" : "Buscar base",
                width: 360,
                items: items
            )
        }
    }

    private var items: [PaletteItem] {
        workspace.databases
            .flatMap { $0.collections.isEmpty ? [$0.name] : $0.collections }
            .map { target in
                PaletteItem(
                    id: target,
                    title: target,
                    detail: target == tab.target ? "Actual" : "",
                    symbol: "cylinder"
                ) { tab.target = target }
            }
    }
}
