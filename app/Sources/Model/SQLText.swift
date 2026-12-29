import Foundation

enum SQLText {
    /// Solo pone comillas si hacen falta. `PostgreSQL` pasa a minúsculas lo que no
    /// las lleva.
    static func identifier(_ name: String, dialect: SqlDialect) -> String {
        let quote = dialect == .mySql ? "`" : "\""
        let isPlain = name.allSatisfy(CompletionEngine.isWord)
            && name.first?.isNumber != true
            && (dialect == .mySql || name == name.lowercased())
        return isPlain
            ? name
            : quote + name.replacingOccurrences(of: quote, with: quote + quote) + quote
    }

    static func identifier(_ table: TableInfo, dialect: SqlDialect) -> String {
        [table.visibleSchema, table.name]
            .compactMap { $0.map { identifier($0, dialect: dialect) } }
            .joined(separator: ".")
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
        guard let dialect = engine.dialect else { return text }
        return statement(in: text, at: selection.location, dialect: dialect) ?? text
    }

    static func statements(in text: String, engine: DatabaseEngine) -> [String] {
        guard let dialect = engine.dialect else { return [text] }
        return splitSql(text: text, dialect: dialect).compactMap { span in
            Range(NSRange(span), in: text).map { String(text[$0]) }
        }
    }

    /// Tras el último `;` sigue contando la sentencia anterior.
    static func statement(in text: String, at location: Int, dialect: SqlDialect) -> String? {
        let statements = splitSql(text: text, dialect: dialect)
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
        guard let dialect = engine.dialect else { return false }
        return [.changesRows, .missingWhere].contains(sqlRisk(text: text, dialect: dialect))
    }
}

/// Sentencia que conviene confirmar antes de ejecutar.
struct RiskyQuery: Equatable {
    let statements: [String]
    let warning: String

    init?(text: String, engine: DatabaseEngine, isInTransaction: Bool) {
        guard let dialect = engine.dialect else { return nil }
        statements = [text]
        if isInTransaction && sqlCommitsImplicitly(text: text, dialect: dialect) {
            warning = "MySQL guardará los cambios de la transacción abierta antes de ejecutarla."
            return
        }
        switch sqlRisk(text: text, dialect: dialect) {
        case .none, .changesRows: return nil
        case .missingWhere: warning = "No tiene WHERE: afectará a todas las filas de la tabla."
        case .irreversible: warning = "Borra datos o estructura y no se puede deshacer."
        }
    }

    /// Avisa de la primera que lo necesite, pero se confirman todas juntas.
    init?(statements: [String], engine: DatabaseEngine, isInTransaction: Bool) {
        var isInTransaction = isInTransaction
        for statement in statements {
            let risk = RiskyQuery(text: statement, engine: engine, isInTransaction: isInTransaction)
            if let risk {
                self.statements = statements
                warning = risk.warning
                return
            }
            // Un UPDATE deja abierta una transacción para las siguientes.
            isInTransaction = isInTransaction || SQLText.needsReview(statement, engine: engine)
        }
        return nil
    }

    var text: String { statements.joined(separator: ";\n") }
}

extension NSRange {
    init(_ span: TextSpan) {
        self.init(location: Int(span.start), length: Int(span.length))
    }
}

extension TableInfo {
    /// El esquema `public` se sobrentiende.
    var visibleSchema: String? { schema == "public" ? nil : schema }

    var displayName: String {
        [visibleSchema, name].compactMap(\.self).joined(separator: ".")
    }
}
