import AppKit
import SwiftUI

/// `TextEditor` cambia las comillas rectas por tipográficas y rompe el SQL, así
/// que se usa `NSTextView` con las sustituciones apagadas.
struct CodeEditor: NSViewRepresentable {
    typealias Completions = (_ text: String, _ location: Int, _ isManual: Bool) -> CompletionList?

    @Binding var text: String
    let highlightsSyntax: Bool
    let selectionChanged: (NSRange) -> Void
    let completions: Completions

    func makeNSView(context: Context) -> NSScrollView {
        let scrollView = NSTextView.scrollableTextView()
        guard let textView = scrollView.documentView as? NSTextView else { return scrollView }
        textView.delegate = context.coordinator
        textView.isRichText = false
        textView.allowsUndo = true
        textView.font = .monospacedSystemFont(ofSize: NSFont.systemFontSize, weight: .regular)
        textView.textColor = .labelColor
        textView.textContainerInset = NSSize(width: 4, height: 8)
        textView.isAutomaticQuoteSubstitutionEnabled = false
        textView.isAutomaticDashSubstitutionEnabled = false
        textView.isAutomaticTextReplacementEnabled = false
        textView.isAutomaticSpellingCorrectionEnabled = false
        textView.isContinuousSpellCheckingEnabled = false
        show(text, in: textView)
        return scrollView
    }

    func updateNSView(_ scrollView: NSScrollView, context: Context) {
        context.coordinator.editor = self
        guard let textView = scrollView.documentView as? NSTextView else { return }
        textView.isEditable = context.environment.isEnabled
        if textView.string != text {
            show(text, in: textView)
        }
    }

    static func dismantleNSView(_ scrollView: NSScrollView, coordinator: Coordinator) {
        coordinator.suggestions.hide()
    }

    func makeCoordinator() -> Coordinator {
        Coordinator(editor: self)
    }

    private func show(_ text: String, in textView: NSTextView) {
        textView.string = text
        if highlightsSyntax {
            SyntaxHighlighter.highlight(textView)
        }
    }

    @MainActor
    final class Coordinator: NSObject, NSTextViewDelegate {
        var editor: CodeEditor
        let suggestions = SuggestionPanel()
        /// Distingue mover el cursor de escribir, que también lo mueve.
        private var isEditing = false
        private var isAccepting = false

        init(editor: CodeEditor) {
            self.editor = editor
        }

        func textView(
            _ textView: NSTextView,
            shouldChangeTextIn affectedCharRange: NSRange,
            replacementString: String?
        ) -> Bool {
            isEditing = true
            return true
        }

        func textDidChange(_ notification: Notification) {
            guard let textView = notification.object as? NSTextView else { return }
            isEditing = false
            editor.text = textView.string
            // Colorear a mitad de un acento muerto lo cancelaría.
            guard !textView.hasMarkedText() else { return }
            if editor.highlightsSyntax {
                SyntaxHighlighter.highlight(textView)
            }
            if !isAccepting {
                suggest(in: textView, isManual: false)
            }
        }

        func textViewDidChangeSelection(_ notification: Notification) {
            guard let textView = notification.object as? NSTextView else { return }
            editor.selectionChanged(textView.selectedRange())
            if !isEditing {
                suggestions.hide()
            }
        }

        func textDidEndEditing(_ notification: Notification) {
            suggestions.hide()
        }

        /// Tab acepta siempre; Intro solo si antes se eligió con las flechas,
        /// para no cambiar por sorpresa lo que se escribió.
        func textView(_ textView: NSTextView, doCommandBy selector: Selector) -> Bool {
            let isVisible = suggestions.isVisible
            switch selector {
            case #selector(NSResponder.cancelOperation), #selector(NSTextView.complete):
                if isVisible {
                    suggestions.hide()
                } else {
                    suggest(in: textView, isManual: true)
                }
            case #selector(NSResponder.moveDown) where isVisible:
                suggestions.moveSelection(by: 1)
            case #selector(NSResponder.moveUp) where isVisible:
                suggestions.moveSelection(by: -1)
            case #selector(NSResponder.insertTab) where isVisible:
                accept(in: textView)
            case #selector(NSResponder.insertNewline) where isVisible && suggestions.wasNavigated:
                accept(in: textView)
            default:
                return false
            }
            return true
        }

        private func suggest(in textView: NSTextView, isManual: Bool) {
            let selection = textView.selectedRange()
            let text = textView.string
            guard selection.length == 0, text.utf16.count <= SyntaxHighlighter.maximumLength,
                  let window = textView.window,
                  let list = editor.completions(text, selection.location, isManual)
            else { return suggestions.hide() }
            let anchor = textView.firstRect(forCharacterRange: list.range, actualRange: nil)
            suggestions.show(list, below: anchor, in: window)
        }

        private func accept(in textView: NSTextView) {
            guard let (completion, range) = suggestions.selected else { return }
            suggestions.hide()
            isAccepting = true
            textView.insertText(completion.text, replacementRange: range)
            isAccepting = false
        }
    }
}
