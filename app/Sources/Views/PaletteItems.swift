import SwiftUI

/// Reúne lo que la paleta puede abrir desde la conexión elegida.
@MainActor
struct PaletteItems {
    let library: ConnectionLibrary
    let selectedID: UUID?
    let select: (UUID) -> Void
    let createConnection: @MainActor @Sendable () -> Void
    let createProject: @MainActor @Sendable () -> Void
    let showShortcuts: @MainActor () -> Void

    func all() -> [PaletteItem] {
        let profile = library.profile(id: selectedID)
        let workspace = profile.map(library.workspace)
        return (workspace.map(tabs) ?? [])
            + (workspace.map(commands) ?? [])
            + connections
            + (workspace.map(databases) ?? [])
            + (workspace.map(tables) ?? [])
            + (workspace.map(objects) ?? [])
            + (workspace.map(favorites) ?? [])
            + [shortcuts, version]
    }

    private var shortcuts: PaletteItem {
        PaletteItem(id: "atajos", title: "Atajos de teclado", detail: "", symbol: "keyboard", action: showShortcuts)
    }

    private var version: PaletteItem {
        let version = Bundle.main.shortVersion
        return PaletteItem(id: "version", title: "Versión \(version)", detail: "Copiar", symbol: "info.circle") {
            NSPasteboard.general.replace(with: "Comalli \(version)")
        }
    }

    private var connections: [PaletteItem] {
        let new = PaletteItem(
            id: "nueva-conexion",
            title: "Nueva conexión",
            detail: "⌘N",
            symbol: "plus",
            action: createConnection
        )
        let project = PaletteItem(
            id: "nuevo-proyecto",
            title: "Nuevo proyecto",
            detail: "⇧⌘N",
            symbol: "folder.badge.plus",
            action: createProject
        )
        let transfer = [
            PaletteItem(id: "importar", title: "Importar conexiones…", detail: "", symbol: "square.and.arrow.down") {
                ConnectionTransfer.importConnections(into: library)
            },
            PaletteItem(id: "exportar", title: "Exportar conexiones…", detail: "", symbol: "square.and.arrow.up") {
                ConnectionTransfer.exportConnections(of: library)
            }
        ]
        return [new, project] + transfer + library.profiles.map { profile in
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
        let purge = PaletteItem(
            id: "vaciar",
            title: "Vaciar base \(workspace.redisDatabase)…",
            detail: profile.name,
            symbol: "trash"
        ) { workspace.sheet = .purge(.database) }
        return (workspace.allowsPurge ? [purge] : []) + [
            PaletteItem(
                id: "recargar",
                title: profile.engine.reloadLabel,
                detail: "⇧⌘R",
                symbol: "arrow.triangle.2.circlepath"
            ) { Task { await workspace.reloadSchema() } },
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

    private func databases(of workspace: Workspace) -> [PaletteItem] {
        guard workspace.profile.engine.dialect != nil else { return [] }
        return workspace.databases.map { node in
            PaletteItem(id: "base-\(node.name)", title: node.name, detail: "Base", symbol: "cylinder") {
                workspace.show(database: node.name)
            }
        }
    }

    private func tables(of workspace: Workspace) -> [PaletteItem] {
        if workspace.profile.engine == .mongodb {
            return workspace.targets.map { target in
                PaletteItem(id: "tabla-\(target)", title: target, detail: "Colección", symbol: "tablecells") {
                    Task { await workspace.browse(nil, in: target) }
                }
            }
        }
        return workspace.schemas.sorted { $0.key < $1.key }.flatMap { target, tables in
            tables.map { table in
                PaletteItem(
                    id: "tabla-\(target)-\(table.displayName)",
                    title: table.displayName,
                    detail: target,
                    symbol: "tablecells"
                ) {
                    Task { await workspace.browse(table, in: target) }
                }
            }
        }
    }

    private func objects(of workspace: Workspace) -> [PaletteItem] {
        workspace.objects.sorted { $0.key < $1.key }.flatMap { database, objects in
            objects.map { object in
                PaletteItem(
                    id: "objeto-\(database)-\(object.kind)-\(object.displayName)-\(object.table ?? "")",
                    title: object.displayName,
                    detail: database,
                    symbol: object.kind.symbolName
                ) { workspace.sheet = .object(object, database: database) }
            }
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
