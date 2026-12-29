import Foundation
import Testing
@testable import Comalli

@MainActor
struct MongoCommandTests {
    private let shop = ConnectionProfile(name: "Pedidos", engine: .mongodb)
    /// Las pestañas no retienen a la biblioteca.
    private let library: ConnectionLibrary
    private let manager = FakeManager(targets: ["tienda.pedidos"])
    private let tab: QueryTab
    private let first = "db.a.updateOne({x: 1}, {$set: {y: 2}})"
    private let second = "db.b.deleteOne({x: 1})"

    init() throws {
        library = .fake(profiles: MemoryStore([shop]), manager: manager)
        tab = try #require(library.workspace(for: shop).selectedTab)
    }

    @Test func runsTheCommandUnderTheCursorAndSaysThereAreMore() async {
        tab.text = "\(first); // nota\n\(second);"
        tab.selection = NSRange(location: (tab.text as NSString).length, length: 0)

        await tab.run()

        #expect(await manager.server.executed == [second])
        #expect(tab.summaries == ["hecho"])
        #expect(tab.notice?.contains("1 de 2") == true)
    }

    @Test func runsEveryCommandOfTheTextOrTheSelection() async {
        tab.text = "\(first); \(second)"
        await tab.runAll()
        #expect(await manager.server.executed == [first, second])
        #expect(tab.summaries == ["hecho", "hecho"])

        tab.selection = NSRange(location: 0, length: (tab.text as NSString).length)
        await tab.run()
        #expect(await manager.server.executed.count == 4)
    }

    @Test func nothingRunsIfACommandIsNotUnderstood() async {
        tab.text = "\(first); db.b.drop()"

        await tab.runAll()

        #expect(tab.errorMessage?.contains("drop") == true)
        #expect(await manager.server.executed.isEmpty)
    }

    @Test func massiveChangesWaitForConfirmation() async throws {
        tab.text = "\(first); db.b.deleteMany({})"

        await tab.runAll()

        let risk = try #require(tab.unconfirmed)
        #expect(risk.statements.count == 2)
        #expect(risk.warning.contains("vacío"))
        #expect(await manager.server.executed.isEmpty)
    }

    @Test func reloadingNeverRepeatsAWrite() async {
        tab.text = first
        await tab.run()
        await tab.refresh()
        #expect(await manager.server.executed == [first])
    }

    @Test func theResultOfAnAggregateIsNotEditable() async throws {
        tab.text = "db.a.aggregate([])"
        await tab.run()

        await #expect(throws: CellEditError.notADocument) { try await tab.editMode(row: 0, column: 2) }
        await #expect(throws: CellEditError.notADocument) { try await tab.toggleDeletion(of: [0]) }
        await #expect(throws: CellEditError.notADocument) { try await tab.startInserting() }
    }

    @Test func passwordsStayOutOfTheDisk() {
        let workspace = library.workspace(for: shop)
        #expect(workspace.holdsCredentials("db.createUser({user: 'ana', pwd: 'x'})"))
        #expect(!workspace.holdsCredentials(first))
    }

    @Test func commentsWithTheMarkOfTheConsole() {
        #expect(LineComment.toggled("a", marker: "//") == "// a")
        #expect(LineComment.toggled("// a", marker: "//") == "a")
    }
}
