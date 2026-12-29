import Foundation

enum SQLText {
    /// Un nombre con espacios o guiones necesita comillas invertidas.
    static func identifier(_ name: String) -> String {
        name.allSatisfy(CompletionEngine.isWord)
            ? name
            : "`\(name.replacingOccurrences(of: "`", with: "``"))`"
    }

    /// Una selección se respeta tal cual, lo que permite ejecutar procedimientos
    /// con `;` dentro.
    static func executableText(
        in text: String,
        selection: NSRange,
        engine: DatabaseEngine
    ) -> String {
        if selection.length > 0, let range = Range(selection, in: text) {
            return String(text[range])
        }
        guard engine == .mysql else { return text }
        return statement(in: text, at: selection.location) ?? text
    }

    /// Tras el último `;` sigue contando la sentencia anterior.
    static func statement(in text: String, at location: Int) -> String? {
        let statements = splitSql(text: text)
        let current = statements.last { Int($0.start) <= location } ?? statements.first
        return current
            .flatMap { Range(NSRange($0), in: text) }
            .map { String(text[$0]) }
    }
}

extension SQLText {
    /// Un `UPDATE` o `DELETE` se ejecuta en una transacción para ver cuántas filas
    /// cambia antes de confirmarlo.
    static func needsReview(_ text: String, engine: DatabaseEngine) -> Bool {
        engine == .mysql && [.changesRows, .missingWhere].contains(sqlRisk(text: text))
    }
}

/// Sentencia que conviene confirmar antes de ejecutar.
struct RiskyQuery: Equatable {
    let text: String
    let warning: String

    init?(text: String, engine: DatabaseEngine, isInTransaction: Bool) {
        guard engine == .mysql else { return nil }
        self.text = text
        if isInTransaction && sqlCommitsImplicitly(text: text) {
            warning = "MySQL guardará los cambios de la transacción abierta antes de ejecutarla."
            return
        }
        switch sqlRisk(text: text) {
        case .none, .changesRows: return nil
        case .missingWhere: warning = "No tiene WHERE: afectará a todas las filas de la tabla."
        case .irreversible: warning = "Borra datos o estructura y no se puede deshacer."
        }
    }
}

extension NSRange {
    init(_ span: TextSpan) {
        self.init(location: Int(span.start), length: Int(span.length))
    }
}
