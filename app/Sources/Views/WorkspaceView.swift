import SwiftUI

struct WorkspaceView: View {
    private struct SchemaRequest: Equatable {
        let isConnected: Bool
        let target: String?
        let isLoaded: Bool
    }

    @Environment(ConnectionLibrary.self) private var library
    let workspace: Workspace

    var body: some View {
        VStack(spacing: 0) {
            TabStrip(workspace: workspace)
            Divider()
            if workspace.isInTransaction {
                TransactionBar(workspace: workspace)
            }
            if let tab = workspace.selectedTab {
                QueryView(workspace: workspace, tab: tab).id(tab.id)
            }
        }
        // Pudo vencer mientras se veía otra conexión.
        .task { await workspace.refreshTransaction() }
        .task(id: isConnected) {
            if isConnected {
                await workspace.loadTargets()
            }
        }
        .task(id: schemaRequest) {
            if isConnected {
                await workspace.loadSchema(of: workspace.selectedTab?.target)
            }
        }
        .afterPause(in: workspace.snapshot) { await library.saveWorkspaces() }
        .onDisappear {
            Task { await library.saveWorkspaces() }
        }
    }

    private var isConnected: Bool {
        library.status(of: workspace.profile.id).isConnected
    }

    private var schemaRequest: SchemaRequest {
        let target = workspace.selectedTab?.target
        return SchemaRequest(
            isConnected: isConnected,
            target: target,
            isLoaded: target.map { workspace.schemas[$0] != nil } ?? false
        )
    }
}

private struct TabStrip: View {
    let workspace: Workspace
    @State private var renamedTab: QueryTab?
    @State private var newName = ""

    var body: some View {
        HStack(spacing: 0) {
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 2) {
                    ForEach(workspace.tabs) { tab in
                        TabButton(workspace: workspace, tab: tab) { rename(tab) }
                    }
                }
                .padding(4)
            }
            Button("Nueva pestaña", systemImage: "plus") { workspace.openTab() }
                .keyboardShortcut("t")
                .help("Nueva pestaña (⌘T)")
            Button("Cerrar pestaña", systemImage: "xmark") {
                if let tab = workspace.selectedTab, workspace.tabs.count > 1 {
                    workspace.close(tab)
                } else {
                    NSApp.keyWindow?.performClose(nil)
                }
            }
            .keyboardShortcut("w")
            .help("Cerrar pestaña (⌘W)")
        }
        .labelStyle(.iconOnly)
        .buttonStyle(.borderless)
        .padding(.trailing, 8)
        .alert("Nombre de la pestaña", isPresented: $renamedTab.isPresent()) {
            TextField("Nombre", text: $newName)
            Button("Guardar") { renamedTab?.name = newName.trimmed }
            Button("Cancelar", role: .cancel) {}
        }
    }

    private func rename(_ tab: QueryTab) {
        newName = tab.name
        renamedTab = tab
    }
}

private struct TabButton: View {
    let workspace: Workspace
    let tab: QueryTab
    let rename: () -> Void

    var body: some View {
        let isSelected = workspace.selectedTab?.id == tab.id
        Button {
            workspace.selectedTabID = tab.id
        } label: {
            HStack(spacing: 4) {
                if tab.isRunning {
                    ProgressView().controlSize(.mini)
                }
                Text(tab.title).lineLimit(1)
            }
            .padding(.horizontal, 10)
            .padding(.vertical, 4)
            .background(isSelected ? Color.accentColor.opacity(0.2) : .clear, in: .rect(cornerRadius: 5))
            .contentShape(.rect)
        }
        .labelStyle(.titleAndIcon)
        .accessibilityAddTraits(isSelected ? .isSelected : [])
        .contextMenu {
            Button("Cambiar nombre…", action: rename)
            Button("Cerrar") { workspace.close(tab) }
                .disabled(workspace.tabs.count == 1)
        }
    }
}
