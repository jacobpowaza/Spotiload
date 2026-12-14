import SafariServices
import SwiftRs
import Tauri
import UIKit
import UniformTypeIdentifiers
import WebKit

private struct PathsArgs: Decodable {
  let paths: [String]
}

private struct URLArgs: Decodable {
  let url: String
}

private struct HapticArgs: Decodable {
  let kind: String
}

private struct WorkingArgs: Decodable {
  let on: Bool
}

/// Presents a document picker and reports the chosen URLs, or nil if the user backs out.
private final class PickerSession: NSObject, UIDocumentPickerDelegate, UIAdaptivePresentationControllerDelegate {
  private var finish: (([URL]?) -> Void)?

  init(_ finish: @escaping ([URL]?) -> Void) {
    self.finish = finish
  }

  private func end(_ urls: [URL]?) {
    let callback = finish
    finish = nil
    callback?(urls)
  }

  func documentPicker(_ controller: UIDocumentPickerViewController, didPickDocumentsAt urls: [URL]) {
    end(urls)
  }

  func documentPickerWasCancelled(_ controller: UIDocumentPickerViewController) {
    end(nil)
  }

  func presentationControllerDidDismiss(_ controller: UIPresentationController) {
    end(nil)
  }
}

/// Reports when the in-app browser closes, by its button or by swiping it away.
private final class BrowserSession: NSObject, SFSafariViewControllerDelegate, UIAdaptivePresentationControllerDelegate {
  private var finish: (() -> Void)?

  init(_ finish: @escaping () -> Void) {
    self.finish = finish
  }

  private func end() {
    let callback = finish
    finish = nil
    callback?()
  }

  func safariViewControllerDidFinish(_ controller: SFSafariViewController) {
    end()
  }

  func presentationControllerDidDismiss(_ controller: UIPresentationController) {
    end()
  }
}

private enum FolderError: LocalizedError {
  case missing
  case denied

  var errorDescription: String? {
    switch self {
    case .missing: return "The Spotify folder has moved or been deleted. Connect it again."
    case .denied: return "iOS no longer allows using that folder. Choose it again."
    }
  }
}

class BridgePlugin: Plugin {
  private let bookmarkKey = "saveFolderBookmark"
  private var session: PickerSession?
  private var browser: BrowserSession?
  /// The folder iOS currently lets the app use. Main thread only.
  private var opened: URL?
  private var background = UIBackgroundTaskIdentifier.invalid

  /// The page scrolls its own lists. Left alone, iOS also lets a swipe drag or bounce the whole screen.
  override func load(webview: WKWebView) {
    webview.scrollView.isScrollEnabled = false
    webview.scrollView.bounces = false
  }

  // MARK: Saving

  /// Copies files out through the Files picker. Opens at the remembered folder when there is one.
  @objc public func exportFiles(_ invoke: Invoke) throws {
    let args = try invoke.parseArgs(PathsArgs.self)
    let urls = args.paths.map { URL(fileURLWithPath: $0) }
    DispatchQueue.main.async {
      let picker = UIDocumentPickerViewController(forExporting: urls, asCopy: true)
      picker.shouldShowFileExtensions = true
      picker.directoryURL = try? self.folder()
      self.present(picker, invoke) { picked in
        invoke.resolve(["saved": picked != nil])
      }
    }
  }

  /// Asks for a folder and remembers it, so later saves need no picker.
  @objc public func linkFolder(_ invoke: Invoke) throws {
    DispatchQueue.main.async {
      let picker = UIDocumentPickerViewController(forOpeningContentTypes: [.folder], asCopy: false)
      self.present(picker, invoke) { picked in
        guard let url = picked?.first else {
          return self.resolveStatus(invoke)
        }
        let scoped = url.startAccessingSecurityScopedResource()
        defer { if scoped { url.stopAccessingSecurityScopedResource() } }
        do {
          let bookmark = try url.bookmarkData(options: [], includingResourceValuesForKeys: nil, relativeTo: nil)
          UserDefaults.standard.set(bookmark, forKey: self.bookmarkKey)
          self.resolveStatus(invoke)
        } catch {
          invoke.reject("iOS didn’t allow using that folder. Use the Files picker instead.")
        }
      }
    }
  }

  @objc public func unlinkFolder(_ invoke: Invoke) throws {
    UserDefaults.standard.removeObject(forKey: bookmarkKey)
    DispatchQueue.main.async { self.release() }
    resolveStatus(invoke)
  }

  @objc public func folderStatus(_ invoke: Invoke) throws {
    resolveStatus(invoke)
  }

  /// Unlocks the remembered folder and returns its path. iOS grants this to the whole app, so
  /// Rust can then read and write the files directly. It lasts until the folder changes.
  @objc public func openFolder(_ invoke: Invoke) throws {
    DispatchQueue.main.async {
      do {
        guard let url = try self.folder() else { throw FolderError.missing }
        if self.opened?.path != url.path {
          self.release()
          guard url.startAccessingSecurityScopedResource() else {
            UserDefaults.standard.removeObject(forKey: self.bookmarkKey)
            throw FolderError.denied
          }
          self.opened = url
        }
        invoke.resolve(["path": url.path, "name": url.lastPathComponent])
      } catch {
        invoke.reject(error.localizedDescription)
      }
    }
  }

  private func release() {
    opened?.stopAccessingSecurityScopedResource()
    opened = nil
  }

  private func folder() throws -> URL? {
    guard let data = UserDefaults.standard.data(forKey: bookmarkKey) else { return nil }
    var stale = false
    guard let url = try? URL(resolvingBookmarkData: data, options: [], relativeTo: nil, bookmarkDataIsStale: &stale) else {
      UserDefaults.standard.removeObject(forKey: bookmarkKey)
      throw FolderError.missing
    }
    if stale {
      let scoped = url.startAccessingSecurityScopedResource()
      defer { if scoped { url.stopAccessingSecurityScopedResource() } }
      if let fresh = try? url.bookmarkData(options: [], includingResourceValuesForKeys: nil, relativeTo: nil) {
        UserDefaults.standard.set(fresh, forKey: bookmarkKey)
      }
    }
    return url
  }

  private func resolveStatus(_ invoke: Invoke) {
    let url = try? folder()
    var status: JsonObject = ["linked": url != nil]
    if let name = url?.lastPathComponent { status["name"] = name }
    invoke.resolve(status)
  }

  private func present(_ picker: UIDocumentPickerViewController, _ invoke: Invoke, _ done: @escaping ([URL]?) -> Void) {
    guard let host = manager.viewController else {
      return invoke.reject("The app isn’t ready yet. Try again.")
    }
    let session = PickerSession { [weak self] urls in
      self?.session = nil
      done(urls)
    }
    // The picker holds its delegate weakly.
    self.session = session
    picker.delegate = session
    picker.presentationController?.delegate = session
    host.present(picker, animated: true)
  }

  // MARK: Clipboard

  /// Detects a link without reading the clipboard, which would show the paste prompt.
  @objc public func clipboardHasLink(_ invoke: Invoke) throws {
    DispatchQueue.main.async {
      UIPasteboard.general.detectPatterns(for: [\.probableWebURL]) { result in
        let found = (try? result.get())?.contains(\.probableWebURL) ?? false
        invoke.resolve(["value": found])
      }
    }
  }

  @objc public func clipboardRead(_ invoke: Invoke) throws {
    DispatchQueue.main.async {
      let board = UIPasteboard.general
      let text = board.string ?? board.url?.absoluteString
      var result: JsonObject = [:]
      if let text = text { result["value"] = text }
      invoke.resolve(result)
    }
  }

  /// Checks without reading, which would show the paste prompt.
  @objc public func clipboardHasImage(_ invoke: Invoke) throws {
    DispatchQueue.main.async { invoke.resolve(["value": UIPasteboard.general.hasImages]) }
  }

  /// The copied picture as base64 JPEG.
  @objc public func clipboardImage(_ invoke: Invoke) throws {
    DispatchQueue.main.async {
      var result: JsonObject = [:]
      if let data = UIPasteboard.general.image?.jpegData(compressionQuality: 0.92) {
        result["value"] = data.base64EncodedString()
      }
      invoke.resolve(result)
    }
  }

  // MARK: System

  /// Shows a web page inside the app, and resolves once it is closed.
  @objc public func browse(_ invoke: Invoke) throws {
    let args = try invoke.parseArgs(URLArgs.self)
    DispatchQueue.main.async {
      guard let url = URL(string: args.url), url.scheme == "https", let host = self.manager.viewController else {
        return invoke.reject("That page couldn’t be opened.")
      }
      let page = SFSafariViewController(url: url)
      let session = BrowserSession { [weak self] in
        self?.browser = nil
        invoke.resolve()
      }
      // Delegates are held weakly.
      self.browser = session
      page.delegate = session
      host.present(page, animated: true)
      page.presentationController?.delegate = session
    }
  }

  @objc public func haptic(_ invoke: Invoke) throws {
    let args = try invoke.parseArgs(HapticArgs.self)
    DispatchQueue.main.async {
      switch args.kind {
      case "success": UINotificationFeedbackGenerator().notificationOccurred(.success)
      case "error": UINotificationFeedbackGenerator().notificationOccurred(.error)
      case "select": UISelectionFeedbackGenerator().selectionChanged()
      default: UIImpactFeedbackGenerator(style: .light).impactOccurred()
      }
      invoke.resolve()
    }
  }

  /// Keeps the screen awake during downloads, and asks for extra time if the app is backgrounded.
  @objc public func working(_ invoke: Invoke) throws {
    let args = try invoke.parseArgs(WorkingArgs.self)
    DispatchQueue.main.async {
      UIApplication.shared.isIdleTimerDisabled = args.on
      self.endBackgroundTask()
      if args.on {
        self.background = UIApplication.shared.beginBackgroundTask { self.endBackgroundTask() }
      }
      invoke.resolve()
    }
  }

  private func endBackgroundTask() {
    guard background != .invalid else { return }
    UIApplication.shared.endBackgroundTask(background)
    background = .invalid
  }

  @objc public func openSpotify(_ invoke: Invoke) throws {
    DispatchQueue.main.async {
      UIApplication.shared.open(URL(string: "spotify:")!, options: [:]) { opened in
        if opened { invoke.resolve() } else { invoke.reject("Spotify isn’t installed on this iPhone.") }
      }
    }
  }
}

@_cdecl("init_plugin_ios_bridge")
func initPlugin() -> Plugin {
  return BridgePlugin()
}
