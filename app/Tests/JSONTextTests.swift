import AppKit
import Testing
@testable import Comalli

@MainActor
struct JSONTextTests {
    @Test func showsOneLineIndentedAndStoresItInOneLine() {
        let text = JSONText(#"{"a": 1.50, "b": []}"#)

        #expect(text.isJSON)
        #expect(text.shown == "{\n  \"a\": 1.50,\n  \"b\": []\n}")
        #expect(text.stored(from: text.shown) == text.stored)
        #expect(text.stored(from: text.shown.replacing("1.50", with: "2")) == #"{"a":2,"b":[]}"#)
        #expect(text.stored(from: "{\n  hola") == "{\n  hola")
    }

    @Test func leavesOtherTextsAsTheyAre() {
        let indented = "{\n\t\"a\": 1\n}"
        #expect(JSONText(indented).isJSON)
        #expect(JSONText(indented).shown == indented)
        #expect(JSONText(indented).stored(from: "{\n}") == "{\n}")
        for plain in ["", "hola", "42", "{roto", "[INFO] listo"] {
            #expect(!JSONText(plain).isJSON)
            #expect(JSONText(plain).shown == plain)
        }
    }

    @Test func savesTheEditedDocumentInOneLine() async throws {
        let manager = FakeManager()
        let library = ConnectionLibrary.fake(profiles: MemoryStore(), manager: manager)
        let profile = ConnectionProfile(name: "Caché", engine: .redis)
        let tab = try #require(library.workspace(for: profile).selectedTab)
        await tab.run()
        let document = try await tab.document(at: 0)

        try await tab.save(document.text.shown.replacing("ana", with: "eva"), over: document)

        let saved = #"a:{"id":7,"cliente":"eva","fila":"0:0"}"#
        #expect(await manager.server.executed.contains(saved))
    }

    @Test func colorsEachLevelOfBrackets() {
        let view = NSTextView(frame: .zero)
        view.string = #"{"a": [1, "x"]}"#
        SyntaxHighlighter.highlight(view, syntax: .json)
        let color = { (index: Int) in
            view.textStorage?.attribute(.foregroundColor, at: index, effectiveRange: nil) as? NSColor
        }

        #expect(color(0) == JSONPalette.color(of: .bracket(level: 0)))
        #expect(color(1) == JSONPalette.color(of: .key))
        #expect(color(6) == JSONPalette.color(of: .bracket(level: 1)))
        #expect(color(7) == JSONPalette.color(of: .number))
        #expect(color(10) == JSONPalette.color(of: .text))
        #expect(color(0) == color(14))
        #expect(color(0) != color(6))
    }
}
