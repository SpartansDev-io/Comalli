import SwiftUI

@main
struct ComalliApp: App {
    @State private var library = ConnectionLibrary.live()

    var body: some Scene {
        Window("Comalli", id: "main") {
            ContentView()
                .environment(library)
                .task { await library.load() }
                .task { await library.observeIdleClosures() }
        }
        .defaultSize(width: 900, height: 560)
    }
}
