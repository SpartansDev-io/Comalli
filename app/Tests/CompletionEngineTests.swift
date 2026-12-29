import Foundation
import Testing
@testable import Comalli

struct CompletionEngineTests {
    /// `|` marca el cursor.
    private func suggestions(
        _ text: String,
        engine: DatabaseEngine = .mysql,
        isManual: Bool = false
    ) -> [String] {
        let parts = text.split(separator: "|", omittingEmptySubsequences: false)
        let list = CompletionEngine(tables: [.orders], engine: engine).completions(
            in: parts.joined(),
            at: parts[0].utf16.count,
            isManual: isManual
        )
        return list?.items.map(\.text) ?? []
    }

    @Test func suggestsColumnsAfterATableOrAlias() {
        #expect(suggestions("SELECT p.| FROM pedidos AS p") == ["id", "cliente", "total"])
        #expect(suggestions("SELECT '🌮', `pedidos`.to| FROM pedidos") == ["total"])
        #expect(suggestions("SELECT x.| FROM pedidos p").isEmpty)
    }

    @Test func suggestsTablesAndKeywordsWhileTyping() {
        #expect(suggestions("SELECT * FROM ped|") == ["pedidos"])
        #expect(suggestions("SEL|") == ["SELECT"])
        #expect(suggestions("S|").isEmpty)
        #expect(suggestions("SELECT cli| FROM pedidos") == ["cliente"])
    }

    @Test func eachEngineHasItsOwnSuggestions() {
        #expect(suggestions(#"{"|"#, engine: .mongodb, isManual: true) == ["id", "cliente", "total"])
        #expect(suggestions("ped|", engine: .redis, isManual: true).isEmpty)
    }

    @Test func replacesOnlyWhatWasTyped() {
        let list = CompletionEngine(tables: [.orders], engine: .mysql)
            .completions(in: "SELECT '🌮' FROM ped", at: 20, isManual: false)
        #expect(list?.range == NSRange(location: 17, length: 3))
    }

    @Test func postgresQuotesNamesAndQualifiesSchemas() {
        let invoices = TableInfo.orders.renamed("Facturas", schema: "ventas")
        let engine = CompletionEngine(tables: [invoices], engine: .postgres)
        let suggest = { (text: String) in
            engine.completions(in: text, at: text.utf16.count, isManual: false)?.items.map(\.text)
        }

        #expect(suggest("SELECT * FROM fac") == [#"ventas."Facturas""#])
        #expect(suggest("SELECT * FROM ventas.") == [#""Facturas""#])
        #expect(SQLText.identifier("a`b", dialect: .mySql) == "`a``b`")
        #expect(SQLText.identifier("2024", dialect: .postgres) == #""2024""#)
    }
}
