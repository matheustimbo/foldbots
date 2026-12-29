import Cocoa
import FlutterMacOS

class MainFlutterWindow: NSWindow {
  private var safePlace: SafePlace?
  private var pictures: Pictures?

  override func awakeFromNib() {
    let flutterViewController = FlutterViewController()
    let windowFrame = self.frame
    self.contentViewController = flutterViewController
    self.setFrame(windowFrame, display: true)

    RegisterGeneratedPlugins(registry: flutterViewController)
    safePlace = SafePlace(messenger: flutterViewController.engine.binaryMessenger)
    pictures = Pictures(messenger: flutterViewController.engine.binaryMessenger)

    super.awakeFromNib()
  }

  /// The red button asks the app as Cmd+Q does: the window stays while a page has something to ask.
  @objc func windowShouldClose(_ sender: NSWindow) -> Bool {
    NSApp.terminate(nil)
    return false
  }
}
