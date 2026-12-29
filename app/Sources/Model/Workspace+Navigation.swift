/// Base de datos del árbol. En MongoDB contiene los destinos que se consultan.
struct DatabaseNode: Identifiable, Equatable {
    let name: String
    let collections: [String]
    var id: String { name }
}

extension Workspace {
    /// Primero las fijadas y al final las del sistema.
    var databases: [DatabaseNode] {
        let nodes = profile.engine == .mongodb
            ? collectionsByDatabase
            : targets.map { DatabaseNode(name: $0, collections: []) }
        let groups = Dictionary(grouping: nodes) { node in
            if pinnedDatabases.contains(node.name) { return 0 }
            return profile.engine.isSystemTarget(node.name) ? 2 : 1
        }
        return groups.sorted { $0.key < $1.key }.flatMap(\.value)
    }

    private var collectionsByDatabase: [DatabaseNode] {
        Dictionary(grouping: targets) { target in
            target.split(separator: ".").first.map(String.init) ?? target
        }
        .map { DatabaseNode(name: $0.key, collections: $0.value) }
        .sorted { $0.name < $1.name }
    }

    /// Bases cuyo nombre, o el de alguna de sus tablas ya leídas, contiene el texto.
    func databases(matching search: String) -> [DatabaseNode] {
        databases.filter { node in
            node.name.localizedCaseInsensitiveContains(search) || hasTable(in: node, matching: search)
        }
    }

    func hasTable(in node: DatabaseNode, matching search: String) -> Bool {
        let names = node.collections.map(collectionName)
            + (schemas[node.name] ?? []).map(\.displayName)
        return names.contains { $0.localizedCaseInsensitiveContains(search) }
    }

    /// El nombre sin la base, que en el árbol ya se ve arriba.
    func collectionName(_ target: String) -> String {
        target.firstIndex(of: ".").map { String(target[target.index(after: $0)...]) } ?? target
    }

    /// Abre una tabla, o una colección si no se da la tabla, y muestra sus
    /// primeras filas.
    func browse(_ table: TableInfo?, in target: String) async {
        await open(text: browsingText(table, target), in: profile.engine == .redis ? nil : target)
    }

    private func browsingText(_ table: TableInfo?, _ target: String) -> String {
        if let table, let dialect = profile.engine.dialect {
            "SELECT * FROM \(SQLText.identifier(table, dialect: dialect))"
        } else {
            profile.engine == .redis ? target : profile.engine.initialQuery
        }
    }

    private func open(text: String, in target: String?) async {
        if let tab = selectedTab, tab.isUntouched {
            tab.text = text
            tab.target = target
        } else {
            openTab(text: text, target: target)
        }
        await selectedTab?.run()
    }

    /// Abre lo que haya bajo un elemento del árbol que contiene filas.
    func browse(_ item: SidebarItem) async {
        switch item {
        case .connection, .database:
            return
        case .collection(_, let target):
            await browse(nil, in: target)
        case .object(_, let object, let database):
            sheet = .object(object, database: database)
        case .table(_, let name, let target):
            guard let table = schemas[target]?.first(where: { $0.displayName == name }) else { return }
            await browse(table, in: target)
        }
    }

    func selectTab(at index: Int) {
        guard tabs.indices.contains(index) else { return }
        selectedTabID = tabs[index].id
    }

    /// Da la vuelta al llegar a un extremo.
    func selectTab(offset: Int) {
        guard let current = tabs.firstIndex(where: { $0.id == selectedTabID }) else { return }
        selectTab(at: (current + offset + tabs.count) % tabs.count)
    }

    func togglePin(of database: String) {
        pinnedDatabases.formSymmetricDifference([database])
    }

    /// Crear o borrar una base cambia la lista del árbol.
    func reloadDatabases(after query: String) async {
        let words = query.uppercased().split(maxSplits: 2, whereSeparator: \.isWhitespace)
        guard profile.engine.dialect != nil, words.count > 2,
              ["CREATE", "DROP"].contains(words[0]), ["DATABASE", "SCHEMA"].contains(words[1])
        else { return }
        await reloadSchema()
    }
}
