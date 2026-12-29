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
        return statement(in: text, at: selection.location, engine: engine) ?? text
    }

    static func statements(in text: String, engine: DatabaseEngine) -> [String] {
        spans(in: text, engine: engine).compactMap { span in
            Range(NSRange(span), in: text).map { String(text[$0]) }
        }
    }

    /// Tras el último `;` sigue contando la sentencia anterior.
    static func statement(in text: String, at location: Int, engine: DatabaseEngine) -> String? {
        let statements = spans(in: text, engine: engine)
        let current = statements.last { Int($0.start) <= location } ?? statements.first
        return current
            .flatMap { Range(NSRange($0), in: text) }
            .map { String(text[$0]) }
    }

    private static func spans(in text: String, engine: DatabaseEngine) -> [TextSpan] {
        switch engine {
        case .mysql, .postgres:
            engine.dialect.map { splitSql(text: text, dialect: $0) } ?? []
        case .mongodb:
            splitMongo(text: text)
        case .redis:
            [TextSpan(start: 0, length: UInt32(text.utf16.count), kind: .statement)]
        }
    }

    /// Un comando de MongoDB que no se entiende se rechaza antes de ejecutar los
    /// anteriores, que no se pueden deshacer.
    static func validate(_ statements: [String], engine: DatabaseEngine) throws {
        guard engine == .mongodb else { return }
        for statement in statements {
            _ = try mongoRisk(text: statement)
        }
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
        if engine == .mongodb {
            guard let warning = Self.mongoWarning(for: text) else { return nil }
            statements = [text]
            self.warning = warning
            return
        }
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

    private static func mongoWarning(for command: String) -> String? {
        switch try? mongoRisk(text: command) {
        case .changesRows:
            "Cambiará o borrará todos los documentos que coincidan. No se puede deshacer."
        case .missingWhere:
            "El filtro está vacío: afectará a todos los documentos de la colección. No se puede deshacer."
        case .irreversible:
            "Guardará el resultado en otra colección y puede reemplazar lo que tenga."
        case .none?, nil:
            nil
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
