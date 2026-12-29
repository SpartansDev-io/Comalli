import SwiftUI

@main
struct ComalliApp: App {
    @NSApplicationDelegateAdaptor private var delegate: AppDelegate

    var body: some Scene {
        let library = delegate.library
        Window("Comalli", id: "main") {
            ContentView()
                .environment(library)
                .task { await library.load() }
                .task { await library.observeIdleClosures() }
        }
        .defaultSize(width: 900, height: 560)
    }
}

@MainActor
final class AppDelegate: NSObject, NSApplicationDelegate {
    let library = ConnectionLibrary.live()

    /// Las pestañas se guardan tras una pausa; salir antes perdería lo último.
    func applicationShouldTerminate(_ sender: NSApplication) -> NSApplication.TerminateReply {
        Task {
            await library.saveWorkspaces()
            await library.saveHistory()
            sender.reply(toApplicationShouldTerminate: true)
        }
        return .terminateLater
    }
}
