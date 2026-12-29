extension Workspace {
    /// Abre una tabla o colección y muestra sus primeras filas.
    func browse(_ table: String, in target: String) async {
        let text = profile.engine == .mysql
            ? "SELECT * FROM \(SQLText.identifier(table))"
            : profile.engine.initialQuery
        if let tab = selectedTab, tab.text.trimmed.isEmpty {
            tab.text = text
            tab.target = target
        } else {
            openTab(text: text, target: target)
        }
        await selectedTab?.run()
    }

    func reloadSchema() async {
        forgetSchema()
        await loadTargets()
    }
}
