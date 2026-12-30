// A headless test double for the SDK calls that the toolkit Button emits.
import Foundation

public typealias CGFloat = Foundation.CGFloat

public protocol EnvironmentKey {
    associatedtype Value
    static var defaultValue: Value { get }
}

public struct EnvironmentValues {
    public var font: Font? { nil }

    public subscript<Key: EnvironmentKey>(key: Key.Type) -> Key.Value {
        get { Key.defaultValue }
        set {}
    }
}

@propertyWrapper
public struct Environment<Value> {
    private let path: KeyPath<EnvironmentValues, Value>

    public init(_ path: KeyPath<EnvironmentValues, Value>) {
        self.path = path
    }

    public var wrappedValue: Value { EnvironmentValues()[keyPath: path] }
}

public protocol View {}
public protocol ViewModifier {
    typealias Content = AnyView
    associatedtype Body: View
    func body(content: Content) -> Body
}

public struct Text: View {
    fileprivate let text: String

    public init(verbatim: String) {
        text = verbatim
    }
}

public struct Font {
    public enum Design { case `default` }
    public enum Weight { case medium }

    fileprivate let size: CGFloat

    public static func system(size: CGFloat, design: Design = .default) -> Font {
        Font(size: size)
    }
}

public struct Color: View {
    public init(red: Double, green: Double, blue: Double) {}
}

public struct RoundedRectangle: View {
    public init(cornerRadius: CGFloat) {}

    public func stroke(_ color: Color, lineWidth: CGFloat) -> RoundedRectangle { self }
}

public struct RecordedButton {
    public let role = "button"
    public let label: String
    public fileprivate(set) var identifier: String?
    public fileprivate(set) var enabled = true
    public fileprivate(set) var fontSize: CGFloat?
    public fileprivate(set) var padding: CGFloat?
    public fileprivate(set) var opacity: Double = 1
    fileprivate let action: () -> Void

    public func activate() -> Bool {
        guard enabled else { return false }
        action()
        return true
    }
}

private protocol ProvidesButton {
    var recordedButton: RecordedButton? { get }
}

public struct Button<Label: View>: View, ProvidesButton {
    fileprivate let recordedButton: RecordedButton?

    public init(action: @escaping () -> Void, label: () -> Label) {
        recordedButton = (label() as? Text).map {
            RecordedButton(label: $0.text, action: action)
        }
    }
}

public struct AnyView: View, ProvidesButton {
    public fileprivate(set) var recordedButton: RecordedButton?

    public init<Content: View>(_ view: Content) {
        recordedButton = (view as? ProvidesButton)?.recordedButton
    }
}

public extension View {
    func accessibilityIdentifier(_ identifier: String) -> AnyView {
        var rendered = AnyView(self)
        rendered.recordedButton?.identifier = identifier
        return rendered
    }

    func disabled(_ disabled: Bool) -> AnyView {
        var rendered = AnyView(self)
        rendered.recordedButton?.enabled = !disabled
        return rendered
    }

    func padding(_ padding: CGFloat) -> AnyView {
        var rendered = AnyView(self)
        rendered.recordedButton?.padding = padding
        return rendered
    }

    func font(_ font: Font?) -> AnyView {
        var rendered = AnyView(self)
        rendered.recordedButton?.fontSize = font?.size
        return rendered
    }

    func opacity(_ opacity: Double) -> AnyView {
        var rendered = AnyView(self)
        rendered.recordedButton?.opacity = opacity
        return rendered
    }

    func foregroundColor(_ color: Color) -> Self { self }
    func fontWeight(_ weight: Font.Weight) -> Self { self }
    func background(_ color: Color) -> Self { self }
    func cornerRadius(_ radius: CGFloat) -> Self { self }
    func overlay<Overlay: View>(_ overlay: Overlay) -> Self { self }
}
