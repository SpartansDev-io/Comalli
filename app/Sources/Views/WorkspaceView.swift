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
            HSplitView {
                ForEach(workspace.visibleTabs) { tab in
                    QueryView(workspace: workspace, tab: tab)
                        .overlay(alignment: .top) { focusMark(for: tab) }
                        .frame(minWidth: 320, maxWidth: .infinity, maxHeight: .infinity)
                }
            }
        }
        // Pudo vencer mientras se veía otra conexión.
        .task { await workspace.refreshTransaction() }
        .task(id: isConnected) {
            // Los grupos de Redis recorren keys: solo se leen al abrirlos.
            if isConnected && workspace.profile.engine != .redis {
                await workspace.loadTargets()
            }
        }
        .task(id: schemaRequest) {
            if isConnected {
                await workspace.loadSchema(of: workspace.selectedTab?.target)
            }
        }
        .afterPause(in: workspace.snapshot) { await library.saveWorkspaces() }
        .onAppear { library.visibleWorkspace = workspace }
        .onDisappear {
            // Al cambiar de conexión, la nueva aparece antes de irse esta.
            if library.visibleWorkspace === workspace {
                library.visibleWorkspace = nil
            }
            Task { await library.saveWorkspaces() }
        }
    }

    @ViewBuilder
    private func focusMark(for tab: QueryTab) -> some View {
        if workspace.isSplit && workspace.selectedTabID == tab.id {
            Color.accentColor.frame(height: 2)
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
        HStack(spacing: 6) {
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
            Button("Dividir panel", systemImage: "rectangle.split.2x1", action: workspace.toggleSplit)
                .keyboardShortcut("d")
                .help("Dividir o unir el panel (⌘D)")
        }
        .background { closeShortcut }
        .labelStyle(.iconOnly)
        .buttonStyle(.borderless)
        .padding(.horizontal, 8)
        .alert("Nombre de la pestaña", isPresented: $renamedTab.isPresent()) {
            TextField("Nombre", text: $newName)
            Button("Guardar") { renamedTab?.name = newName.trimmed }
            Button("Cancelar", role: .cancel) {}
        }
    }

    /// Aquí y no en el menú: desde el menú, ⌘W cerraría la pestaña que queda
    /// detrás de una hoja abierta.
    private var closeShortcut: some View {
        Button("Cerrar pestaña") {
            if let tab = workspace.selectedTab, workspace.tabs.count > 1 {
                workspace.close(tab)
            } else {
                NSApp.terminate(nil)
            }
        }
        .keyboardShortcut("w")
        .opacity(0)
        .accessibilityHidden(true)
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
    @State private var isHovered = false

    private var isSelected: Bool { workspace.selectedTab?.id == tab.id }

    var body: some View {
        HStack(spacing: 0) {
            if workspace.tabs.count > 1 {
                closeButton
            }
            selectButton
        }
        .background(background, in: .rect(cornerRadius: 5))
        .contentShape(.rect)
        .onHover { isHovered = $0 }
        .contextMenu {
            Button("Cambiar nombre…", action: rename)
            Button("Cerrar") { workspace.close(tab) }
                .disabled(workspace.tabs.count == 1)
        }
    }

    private var background: Color {
        if isSelected {
            return .accentColor.opacity(0.2)
        }
        return isHovered ? .primary.opacity(0.06) : .clear
    }

    /// Ocupa su lugar aunque no se vea, para que el título no salte al pasar el
    /// cursor.
    private var closeButton: some View {
        Button { workspace.close(tab) } label: {
            Image(systemName: "xmark")
                .font(.system(size: 9, weight: .semibold))
                .frame(width: 18, height: 18)
                .contentShape(.rect)
        }
        .padding(.leading, 4)
        .opacity(isSelected || isHovered ? 1 : 0)
        .help(isSelected ? "Cerrar pestaña (⌘W)" : "Cerrar pestaña")
        .accessibilityLabel("Cerrar \(tab.title)")
    }

    private var selectButton: some View {
        Button {
            workspace.selectedTabID = tab.id
        } label: {
            HStack(spacing: 4) {
                if tab.isRunning {
                    ProgressView().controlSize(.mini)
                }
                Text(tab.title).lineLimit(1)
            }
            .padding(.leading, workspace.tabs.count > 1 ? 4 : 10)
            .padding(.trailing, 10)
            .padding(.vertical, 4)
            .contentShape(.rect)
        }
        .labelStyle(.titleAndIcon)
        .accessibilityAddTraits(isSelected ? .isSelected : [])
    }
}
