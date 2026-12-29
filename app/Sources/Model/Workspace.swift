import Foundation
import Observation

/// Pestañas abiertas de una conexión, tal como se guardan.
struct SavedWorkspace: Codable, Equatable, Sendable {
    var tabs: [SavedTab] = []
    var selectedTabID: UUID?
    /// La otra pestaña visible, si el panel está dividido.
    var splitTabID: UUID?
    /// Bases fijadas al principio del árbol. Falta en archivos anteriores.
    var pinnedDatabases: Set<String>?
}

/// Editor de una conexión: sus pestañas y el esquema que comparten.
@MainActor
@Observable
final class Workspace {
    private(set) var profile: ConnectionProfile
    private(set) var tabs: [QueryTab] = []
    /// Pestañas visibles: una, o dos con el panel dividido.
    private(set) var panes: [UUID] = []
    private var focusedPane = 0
    /// El teclado debe pasar al editor de la pestaña recién elegida.
    @ObservationIgnored private var needsEditorFocus = false
    private(set) var targets: [String] = []
    /// Tablas por base de datos. Se leen una vez y se olvidan si cambian.
    private(set) var schemas: [String: [TableInfo]] = [:]
    private(set) var schemaErrors: [String: String] = [:]
    var pinnedDatabases: Set<String> = []
    /// Procedimientos, triggers y demás, por base de datos.
    var objects: [String: [DatabaseObject]] = [:]
    var objectErrors: [String: String] = [:]
    /// Prefijos de las keys de Redis. Nada hasta leerlos.
    private(set) var keyGroups: [String]?
    var sheet: WorkspaceSheet?
    private(set) var closedTabs: [SavedTab] = []
    private(set) var isInTransaction = false
    /// Cambia con cada consulta: la inactividad deshace la transacción.
    private(set) var activity = 0
    var errorMessage: String?
    private(set) var isReloading = false
    private(set) weak var library: ConnectionLibrary?

    init(profile: ConnectionProfile, saved: SavedWorkspace?, library: ConnectionLibrary) {
        self.profile = profile
        self.library = library
        pinnedDatabases = saved?.pinnedDatabases ?? []
        tabs = (saved?.tabs ?? []).map { QueryTab($0, workspace: self) }
        if tabs.isEmpty {
            openTab(text: profile.engine.initialQuery)
        }
        let saved = [saved?.selectedTabID, saved?.splitTabID].compactMap(\.self)
        let visible = saved.filter { id in tabs.contains { $0.id == id } }
        panes = visible.isEmpty ? [tabs[0].id] : visible
        needsEditorFocus = false
    }

    /// La pestaña del panel con el foco. Elegir una que ya está visible solo mueve
    /// el foco.
    var selectedTabID: UUID? {
        get { panes.indices.contains(focusedPane) ? panes[focusedPane] : panes.first }
        set {
            guard let newValue, newValue != selectedTabID else { return }
            needsEditorFocus = true
            if let pane = panes.firstIndex(of: newValue) {
                focusedPane = pane
            } else if panes.isEmpty {
                panes = [newValue]
            } else {
                panes[focusedPane] = newValue
            }
        }
    }

    var selectedTab: QueryTab? {
        tabs.first { $0.id == selectedTabID }
    }

    var visibleTabs: [QueryTab] {
        panes.compactMap { id in tabs.first { $0.id == id } }
    }

    var isSplit: Bool { panes.count > 1 }

    /// Cierto una sola vez, para la pestaña que el usuario acaba de elegir. Al
    /// mostrar otra conexión el foco se queda en el árbol.
    func takeEditorFocus(for tab: QueryTab) -> Bool {
        guard needsEditorFocus, selectedTabID == tab.id else { return false }
        needsEditorFocus = false
        return true
    }

    /// Al dividir, el segundo panel muestra otra pestaña abierta o una nueva.
    func toggleSplit() {
        guard let selected = selectedTab else { return }
        needsEditorFocus = true
        guard !isSplit else {
            panes = [selected.id]
            focusedPane = 0
            return
        }
        let other = tabs.first { $0.id != selected.id }?.id
        if let other {
            panes.append(other)
        } else {
            let new = QueryTab(SavedTab(target: selected.target), workspace: self)
            tabs.append(new)
            panes.append(new.id)
        }
        focusedPane = 1
    }

    var snapshot: SavedWorkspace {
        SavedWorkspace(
            tabs: tabs.map(\.saved),
            selectedTabID: selectedTabID,
            splitTabID: panes.first { $0 != selectedTabID },
            pinnedDatabases: pinnedDatabases
        )
    }

    /// El texto que pone una contraseña no llega al disco.
    var saved: SavedWorkspace {
        var saved = snapshot
        for index in saved.tabs.indices where holdsCredentials(saved.tabs[index].text) {
            saved.tabs[index].text = ""
        }
        return saved
    }

    func tables(for tab: QueryTab) -> [TableInfo] {
        tab.target.flatMap { schemas[$0] } ?? []
    }

    func openTab(text: String = "", target: String? = nil) {
        let saved = SavedTab(text: text, target: target ?? selectedTab?.target)
        tabs.append(QueryTab(saved, workspace: self))
        selectedTabID = saved.id
    }

    func reopenTab() {
        guard let saved = closedTabs.popLast() else { return }
        tabs.append(QueryTab(saved, workspace: self))
        selectedTabID = saved.id
    }

    /// Lleva a una pestaña de esa base. Nunca cambia el destino de una consulta ya
    /// escrita, que podría acabar ejecutándose en la base equivocada.
    func show(database: String) {
        guard selectedTab?.target != database else { return }
        if let tab = tabs.first(where: { $0.target == database }) {
            selectedTabID = tab.id
        } else if let tab = ([selectedTab].compactMap(\.self) + tabs).first(where: \.isUntouched) {
            tab.target = database
            selectedTabID = tab.id
        } else {
            openTab(target: database)
        }
        // El teclado se queda en el árbol, para seguir recorriéndolo.
        needsEditorFocus = false
    }

    func close(_ tab: QueryTab) {
        guard tabs.count > 1, let index = tabs.firstIndex(where: { $0.id == tab.id }) else { return }
        guard !tab.isBlockedByEdits() else { return selectedTabID = tab.id }
        tab.cancel()
        tabs.remove(at: index)
        if !tab.text.trimmed.isEmpty {
            closedTabs = closedTabs.suffix(9) + [tab.saved]
        }
        guard panes.contains(tab.id) else { return }
        panes.removeAll { $0 == tab.id }
        needsEditorFocus = true
        focusedPane = 0
        if panes.isEmpty {
            panes = [tabs[min(index, tabs.count - 1)].id]
        }
    }

    var hasPendingEdits: Bool { tabs.contains { !$0.pending.isEmpty } }

    func update(_ profile: ConnectionProfile) {
        self.profile = profile
        forgetSchema()
    }

    func forgetSchema() {
        targets = []
        schemas = [:]
        schemaErrors = [:]
        objects = [:]
        objectErrors = [:]
        keyGroups = nil
    }

    func holdsCredentials(_ text: String) -> Bool {
        guard profile.engine != .mongodb else { return mongoMentionsCredentials(text: text) }
        return profile.engine.dialect.map { sqlMentionsCredentials(text: text, dialect: $0) } ?? false
    }
}

// MARK: - Servidor

extension Workspace {
    func loadTargets() async {
        do {
            show(targets: try await library?.targets(of: profile) ?? [])
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    /// Lo leído se conserva hasta tener lo nuevo: así el árbol no se cierra y, si
    /// falla, no queda vacío.
    func reloadSchema() async {
        guard !isReloading, let library else { return }
        isReloading = true
        defer { isReloading = false }
        await library.reportingErrors {
            let targets = try await library.targets(of: profile)
            forgetSchema()
            show(targets: targets)
        }
    }

    private func show(targets names: [String]) {
        errorMessage = nil
        guard profile.engine != .redis else { return keyGroups = names }
        targets = names
        tabs.forEach(ensureTarget)
    }

    func forgetSchema(of target: String) {
        schemas[target] = nil
        schemaErrors[target] = nil
        objects[target] = nil
        objectErrors[target] = nil
    }

    func loadTargetsIfNeeded(for tab: QueryTab) async throws {
        if targets.isEmpty && profile.engine != .redis {
            targets = try await library?.targets(of: profile) ?? []
        }
        ensureTarget(of: tab)
    }

    /// Sin el esquema el editor funciona igual, solo que sin autocompletar.
    func loadSchema(of target: String?) async {
        guard let target, schemas[target] == nil, let library else { return }
        do {
            schemas[target] = try await library.describe(target, on: profile)
            schemaErrors[target] = nil
        } catch is CancellationError {
            return
        } catch {
            schemaErrors[target] = error.localizedDescription
        }
    }

    func query(_ request: QueryRequest) async throws -> QueryPage {
        guard let library else { throw ConnectionError.NotConnected }
        do {
            // Si la transacción que se ve en pantalla ya venció, el núcleo rechaza la
            // consulta en lugar de guardarla sin confirmar.
            let request = isInTransaction ? request.requiringTransaction() : request
            let page = try await library.query(request, on: profile)
            await didUseConnection()
            return page
        } catch {
            let wasInTransaction = isInTransaction
            await didUseConnection()
            guard wasInTransaction && !isInTransaction, error as? ConnectionError != .TransactionLost
            else { throw error }
            throw ConnectionFailure(
                reason: error.localizedDescription + " Se deshizo la transacción que estaba abierta."
            )
        }
    }

    /// Un error, una cancelación o el tiempo pueden cerrar la transacción, así que
    /// el estado siempre se le pregunta al núcleo.
    func refreshTransaction() async {
        guard profile.engine.dialect != nil, let library else { return }
        isInTransaction = await library.hasOpenTransaction(profile)
    }

    func endTransaction(commit: Bool) async throws {
        guard let library else { return }
        do {
            try await library.endTransaction(profile, commit: commit)
            await refreshTransaction()
        } catch {
            await refreshTransaction()
            throw error
        }
    }

    private func didUseConnection() async {
        await refreshTransaction()
        activity += 1
    }

    func fullRow(_ request: RowRequest) async throws -> RowDocument {
        guard let library else { throw ConnectionError.NotConnected }
        return try await library.fullRow(request, on: profile)
    }

    func exportCSV(
        _ request: QueryRequest,
        columns: [String],
        to file: URL
    ) async throws -> ExportSummary {
        guard let library else { throw ConnectionError.NotConnected }
        return try await library.exportCSV(request, columns: columns, to: file, on: profile)
    }

    func cancelQuery(id: String) {
        library?.cancelQuery(id: id)
    }

    func didExecute(_ query: String, target: String?) {
        if !holdsCredentials(query) {
            library?.history.record(query, target: target, connection: profile.id)
        }
        let changesSchema = ["CREATE", "ALTER", "DROP", "RENAME"].contains {
            query.trimmed.uppercased().hasPrefix($0)
        }
        if let target, changesSchema {
            forgetSchema(of: target)
        }
    }

    /// Una consulta escrita conserva su destino aunque ya no aparezca en la lista:
    /// es mejor que falle a que se ejecute en otra base.
    private func ensureTarget(of tab: QueryTab) {
        guard !targets.isEmpty, tab.target == nil || tab.isUntouched,
              tab.target.map(targets.contains) != true
        else { return }
        tab.target = targets.first { $0 == profile.database }
            ?? targets.first { !profile.engine.isSystemTarget($0) }
            ?? targets.first
    }
}
