import SwiftUI

/// Reúne lo que la paleta puede abrir desde la conexión elegida.
@MainActor
struct PaletteItems {
    let library: ConnectionLibrary
    let selectedID: UUID?
    let select: (UUID) -> Void
    let createConnection: @MainActor @Sendable () -> Void

    func all() -> [PaletteItem] {
        let profile = library.profile(id: selectedID)
        let workspace = profile.map(library.workspace)
        return (workspace.map(tabs) ?? [])
            + (workspace.map(commands) ?? [])
            + connections
            + (workspace.map(tables) ?? [])
            + (workspace.map(favorites) ?? [])
    }

    private var connections: [PaletteItem] {
        let new = PaletteItem(
            id: "nueva-conexion",
            title: "Nueva conexión",
            detail: "⌘N",
            symbol: "plus",
            action: createConnection
        )
        return [new] + library.profiles.map { profile in
            PaletteItem(
                id: "conexion-\(profile.id)",
                title: profile.name,
                detail: profile.project.nilIfEmpty ?? "Conexión",
                symbol: profile.engine.symbolName
            ) { select(profile.id) }
        }
    }

    private func tabs(of workspace: Workspace) -> [PaletteItem] {
        workspace.tabs.map { tab in
            PaletteItem(
                id: "pestana-\(tab.id)",
                title: tab.title,
                detail: "Pestaña",
                symbol: "square.on.square"
            ) { workspace.selectedTabID = tab.id }
        }
    }

    private func commands(for workspace: Workspace) -> [PaletteItem] {
        let profile = workspace.profile
        let isConnected = library.status(of: profile.id).isConnected
        return [
            PaletteItem(id: "nueva-pestana", title: "Nueva pestaña", detail: "⌘T", symbol: "plus") {
                workspace.openTab()
            },
            PaletteItem(
                id: "dividir",
                title: workspace.isSplit ? "Unir panel" : "Dividir panel",
                detail: "⌘D",
                symbol: "rectangle.split.2x1",
                action: workspace.toggleSplit
            ),
            PaletteItem(
                id: "conectar",
                title: isConnected ? "Desconectar" : "Conectar",
                detail: profile.name,
                symbol: "bolt"
            ) {
                Task {
                    if isConnected {
                        await library.disconnect(profile.id)
                    } else {
                        await library.connect(profile)
                    }
                }
            }
        ]
    }

    private func tables(of workspace: Workspace) -> [PaletteItem] {
        if workspace.profile.engine == .mongodb {
            return workspace.targets.map { browse($0, in: $0, workspace: workspace) }
        }
        return workspace.schemas.sorted { $0.key < $1.key }.flatMap { target, tables in
            tables.map { browse($0.name, in: target, workspace: workspace) }
        }
    }

    private func browse(_ table: String, in target: String, workspace: Workspace) -> PaletteItem {
        PaletteItem(
            id: "tabla-\(target)-\(table)",
            title: table,
            detail: table == target ? "Colección" : target,
            symbol: "tablecells"
        ) {
            Task { await workspace.browse(table, in: target) }
        }
    }

    private func favorites(of workspace: Workspace) -> [PaletteItem] {
        library.history
            .entries(of: workspace.profile.id, matching: "", onlyFavorites: true)
            .map { entry in
                PaletteItem(
                    id: "favorita-\(entry.id)",
                    title: entry.text.replacingOccurrences(of: "\n", with: " "),
                    detail: "Favorita",
                    symbol: "star"
                ) { workspace.openTab(text: entry.text, target: entry.target) }
            }
    }
}
