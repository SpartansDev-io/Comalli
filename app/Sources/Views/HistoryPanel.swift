import SwiftUI

struct HistoryPanel: View {
    @Environment(ConnectionLibrary.self) private var library
    let workspace: Workspace
    let close: () -> Void
    @State private var search = ""
    @State private var onlyFavorites = false

    var body: some View {
        let entries = library.history.entries(
            of: workspace.profile.id,
            matching: search.trimmed,
            onlyFavorites: onlyFavorites
        )
        VStack(spacing: 8) {
            Picker("Mostrar", selection: $onlyFavorites) {
                Text("Historial").tag(false)
                Text("Favoritas").tag(true)
            }
            .pickerStyle(.segmented)
            .labelsHidden()
            TextField("Buscar", text: $search).textFieldStyle(.roundedBorder)
            List(entries) { entry in
                HistoryRow(entry: entry) {
                    workspace.openTab(text: entry.text, target: entry.target)
                    close()
                }
            }
            .overlay {
                if entries.isEmpty {
                    ContentUnavailableView("Sin consultas", systemImage: "clock")
                }
            }
            HStack {
                Text("No se guardan resultados ni contraseñas.")
                    .font(.caption)
                    .foregroundStyle(.secondary)
                Spacer()
                Button("Borrar historial", role: .destructive) {
                    library.history.clear(connection: workspace.profile.id)
                }
                .help("Las favoritas se conservan")
            }
        }
        .padding()
        .frame(width: 460, height: 420)
    }
}

private struct HistoryRow: View {
    @Environment(ConnectionLibrary.self) private var library
    let entry: HistoryEntry
    let open: () -> Void

    var body: some View {
        HStack {
            Button(action: open) {
                VStack(alignment: .leading, spacing: 2) {
                    Text(entry.text)
                        .font(.system(.callout, design: .monospaced))
                        .lineLimit(2)
                        .multilineTextAlignment(.leading)
                    Text([entry.target, entry.date.formatted()].compactMap(\.self).joined(separator: ", "))
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .contentShape(.rect)
            }
            .help("Abrir en una pestaña nueva")
            Button("Favorita", systemImage: entry.isFavorite ? "star.fill" : "star") {
                library.history.toggleFavorite(entry.id)
            }
            .labelStyle(.iconOnly)
        }
        .buttonStyle(.borderless)
        .contextMenu {
            Button("Borrar", role: .destructive) { library.history.remove(entry.id) }
        }
    }
}
