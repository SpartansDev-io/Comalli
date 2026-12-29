import AppKit
import SwiftUI

/// `TextEditor` cambia las comillas rectas por tipográficas y rompe el SQL, así
/// que se usa `NSTextView` con las sustituciones apagadas.
struct CodeEditor: NSViewRepresentable {
    typealias Completions = (_ text: String, _ location: Int, _ isManual: Bool) -> CompletionList?

    @Binding var text: String
    var isEditable = true
    let syntax: SqlDialect?
    var focused: () -> Void = {}
    /// Se consulta en cada actualización: dice si debe tomar el teclado.
    var takesFocus: () -> Bool = { false }
    var selectionChanged: (NSRange) -> Void = { _ in }
    var completions: Completions = { _, _, _ in nil }

    func makeNSView(context: Context) -> NSScrollView {
        let textView = FocusReportingTextView(frame: .zero)
        textView.focused = { [weak coordinator = context.coordinator] in
            coordinator?.editor.focused()
        }
        textView.attached = { [weak coordinator = context.coordinator] textView in
            coordinator?.takeFocusIfNeeded(textView)
        }
        textView.delegate = context.coordinator
        textView.dialect = { [weak coordinator = context.coordinator] in coordinator?.editor.syntax }
        textView.minSize = .zero
        textView.maxSize = NSSize(width: CGFloat.greatestFiniteMagnitude, height: .greatestFiniteMagnitude)
        textView.isVerticallyResizable = true
        textView.autoresizingMask = .width
        textView.textContainer?.widthTracksTextView = true
        textView.isRichText = false
        textView.allowsUndo = true
        textView.usesFindBar = true
        textView.isIncrementalSearchingEnabled = true
        textView.font = .monospacedSystemFont(ofSize: NSFont.systemFontSize, weight: .regular)
        textView.textColor = .labelColor
        textView.textContainerInset = NSSize(width: 4, height: 8)
        textView.isAutomaticQuoteSubstitutionEnabled = false
        textView.isAutomaticDashSubstitutionEnabled = false
        textView.isAutomaticTextReplacementEnabled = false
        textView.isAutomaticSpellingCorrectionEnabled = false
        textView.isContinuousSpellCheckingEnabled = false
        show(text, in: textView)

        let scrollView = NSScrollView()
        scrollView.hasVerticalScroller = true
        scrollView.documentView = textView
        return scrollView
    }

    func updateNSView(_ scrollView: NSScrollView, context: Context) {
        context.coordinator.editor = self
        guard let textView = scrollView.documentView as? NSTextView else { return }
        textView.isEditable = isEditable
        if textView.string != text {
            show(text, in: textView)
        }
        context.coordinator.takeFocusIfNeeded(textView)
    }

    static func dismantleNSView(_ scrollView: NSScrollView, coordinator: Coordinator) {
        coordinator.suggestions.hide()
    }

    func makeCoordinator() -> Coordinator {
        Coordinator(editor: self)
    }

    private func show(_ text: String, in textView: NSTextView) {
        textView.string = text
        if let syntax {
            SyntaxHighlighter.highlight(textView, dialect: syntax)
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

        func takeFocusIfNeeded(_ textView: NSTextView) {
            guard textView.window != nil, editor.takesFocus() else { return }
            // Cambiar el foco avisa a la vista, que aún se está actualizando.
            Task {
                textView.window?.makeFirstResponder(textView)
            }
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
            if let syntax = editor.syntax {
                SyntaxHighlighter.highlight(textView, dialect: syntax)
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
            case #selector(NSResponder.insertNewline):
                insertIndentedNewline(in: textView)
            default:
                return false
            }
            return true
        }

        /// La línea nueva empieza donde empezaba la anterior.
        private func insertIndentedNewline(in textView: NSTextView) {
            let text = textView.string as NSString
            let cursor = textView.selectedRange().location
            let start = text.lineRange(for: NSRange(location: cursor, length: 0)).location
            let line = text.substring(with: NSRange(location: start, length: cursor - start))
            let indentation = line.prefix { $0 == " " || $0 == "\t" }
            textView.insertText("\n" + indentation, replacementRange: textView.selectedRange())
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

final class FocusReportingTextView: NSTextView {
    var focused: (() -> Void)?
    var attached: ((NSTextView) -> Void)?
    var dialect: (() -> SqlDialect?)?

    override func viewDidMoveToWindow() {
        super.viewDidMoveToWindow()
        attached?(self)
    }

    override func becomeFirstResponder() -> Bool {
        let isFocused = super.becomeFirstResponder()
        if isFocused {
            focused?()
        }
        return isFocused
    }
}
