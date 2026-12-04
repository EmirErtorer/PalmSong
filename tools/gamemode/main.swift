// A full-screen window that makes macOS turn Game Mode on, which doubles how
// often the Mac talks to Bluetooth controllers. Closes itself after the given
// number of seconds, or on Esc.
import AppKit

final class Delegate: NSObject, NSApplicationDelegate {
    var window: NSWindow!
    let seconds = CommandLine.arguments.dropFirst().compactMap(Double.init).first ?? 60
    let text = CommandLine.arguments.count > 2 ? CommandLine.arguments[2] : "Bluetooth test running in Game Mode."

    func applicationDidFinishLaunching(_: Notification) {
        let screen = NSScreen.main!.frame
        window = NSWindow(contentRect: screen.insetBy(dx: 200, dy: 150),
                          styleMask: [.titled, .resizable, .closable], backing: .buffered, defer: false)
        window.collectionBehavior = .fullScreenPrimary
        window.backgroundColor = .black
        let t = NSTextField(labelWithString: text + "\n\nThis closes by itself. Esc closes it now.")
        t.font = .systemFont(ofSize: 24)
        t.textColor = .white
        t.alignment = .center
        t.translatesAutoresizingMaskIntoConstraints = false
        let v = window.contentView!
        v.addSubview(t)
        t.centerXAnchor.constraint(equalTo: v.centerXAnchor).isActive = true
        t.centerYAnchor.constraint(equalTo: v.centerYAnchor).isActive = true
        window.makeKeyAndOrderFront(nil)
        NSApp.activate(ignoringOtherApps: true)
        window.toggleFullScreen(nil)
        NSEvent.addLocalMonitorForEvents(matching: .keyDown) { e in
            if e.keyCode == 53 { NSApp.terminate(nil) }
            return e
        }
        DispatchQueue.main.asyncAfter(deadline: .now() + seconds) { NSApp.terminate(nil) }
    }
}

let app = NSApplication.shared
let delegate = Delegate()
app.delegate = delegate
app.setActivationPolicy(.regular)
app.run()
