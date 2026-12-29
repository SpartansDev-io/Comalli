import SwiftUI

struct QueryView: View {
    @Environment(ConnectionLibrary.self) private var library
    let profile: ConnectionProfile
    @Bindable var workspace: QueryWorkspace

    var body: some View {
        VSplitView {
            VStack(spacing: 0) {
                controls
                CodeEditor(text: $workspace.text)
            }
            .frame(minHeight: 100, idealHeight: 180)
            VStack(spacing: 0) {
                results.frame(maxWidth: .infinity, maxHeight: .infinity)
                Divider()
                PageBar(workspace: workspace)
            }
            .frame(minHeight: 140)
            .layoutPriority(1)
        }
        .task(id: library.status(of: profile.id).isConnected) {
            if library.status(of: profile.id).isConnected {
                await workspace.loadTargets()
            }
        }
    }

    private var controls: some View {
        HStack {
            Text(profile.engine.queryLabel).foregroundStyle(.secondary)
            if !workspace.targets.isEmpty {
                Picker("Consultar en", selection: $workspace.target) {
                    ForEach(workspace.targets, id: \.self) { Text($0).tag(Optional($0)) }
                }
                .labelsHidden()
                .fixedSize()
            }
            Spacer()
            if workspace.isRunning {
                ProgressView().controlSize(.small)
            }
            Button("Ejecutar", systemImage: "play.fill") {
                Task { await workspace.run() }
            }
            .keyboardShortcut(.return)
            .disabled(workspace.isRunning)
            .help("Ejecutar (⌘↩)")
        }
        .padding(8)
    }

    @ViewBuilder private var results: some View {
        if let errorMessage = workspace.errorMessage {
            ContentUnavailableView {
                Label("No se pudo ejecutar", systemImage: "exclamationmark.triangle")
            } description: {
                Text(errorMessage).textSelection(.enabled)
            }
        } else if let affectedRows = workspace.page?.affectedRows {
            ContentUnavailableView(
                "Listo",
                systemImage: "checkmark.circle",
                description: Text("Filas afectadas: \(affectedRows)")
            )
        } else if let page = workspace.page {
            ResultGrid(page: page, revision: workspace.revision)
        } else {
            ContentUnavailableView(
                "Sin resultados todavía",
                systemImage: "tablecells",
                description: Text("Ejecuta la consulta con ⌘↩.")
            )
        }
    }
}

private struct PageBar: View {
    let workspace: QueryWorkspace

    var body: some View {
        HStack {
            if let page = workspace.page {
                Text("Página \(workspace.pageNumber), \(page.rows.count) filas, \(formattedElapsed)")
                    .foregroundStyle(.secondary)
                    .monospacedDigit()
            }
            Spacer()
            Button("Página anterior", systemImage: "chevron.left") {
                Task { await workspace.showPreviousPage() }
            }
            .disabled(workspace.isRunning || !workspace.hasPreviousPage)
            Button("Página siguiente", systemImage: "chevron.right") {
                Task { await workspace.showNextPage() }
            }
            .disabled(workspace.isRunning || !workspace.hasNextPage)
        }
        .labelStyle(.iconOnly)
        .buttonStyle(.borderless)
        .font(.callout)
        .padding(8)
    }

    private var formattedElapsed: String {
        workspace.elapsed.formatted(.units(allowed: [.seconds, .milliseconds], width: .narrow))
    }
}
