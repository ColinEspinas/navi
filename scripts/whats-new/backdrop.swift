// Something to see behind a translucent window: a window of soft colours over
// the whole screen, under every other of the rehearsal. The user's own
// wallpaper and windows then never show in a picture.
//
//     swift scripts/whats-new/backdrop.swift
//
// It is there until it is ended. It takes no key and no click.
import AppKit

final class Colours: NSView {
    override func draw(_ dirty: NSRect) {
        let sky = NSGradient(colors: [
            NSColor(srgbRed: 0.16, green: 0.22, blue: 0.55, alpha: 1),
            NSColor(srgbRed: 0.55, green: 0.36, blue: 0.78, alpha: 1),
            NSColor(srgbRed: 0.98, green: 0.60, blue: 0.52, alpha: 1),
            NSColor(srgbRed: 1.00, green: 0.82, blue: 0.55, alpha: 1),
        ])!
        sky.draw(in: bounds, angle: -62)
        // Hills, each nearer and darker than the one before.
        let hills: [(CGFloat, CGFloat, CGFloat, NSColor)] = [
            (0.46, 0.07, 1.3, NSColor(srgbRed: 0.62, green: 0.33, blue: 0.62, alpha: 0.75)),
            (0.32, 0.09, 0.9, NSColor(srgbRed: 0.36, green: 0.22, blue: 0.56, alpha: 0.85)),
            (0.17, 0.06, 1.7, NSColor(srgbRed: 0.14, green: 0.14, blue: 0.36, alpha: 0.95)),
        ]
        for (height, swell, waves, colour) in hills {
            let hill = NSBezierPath()
            hill.move(to: .zero)
            for step in 0...200 {
                let along = CGFloat(step) / 200
                let up = height + swell * sin(along * .pi * 2 * waves + height * 9)
                hill.line(to: NSPoint(x: along * bounds.width, y: up * bounds.height))
            }
            hill.line(to: NSPoint(x: bounds.width, y: 0))
            colour.setFill()
            hill.fill()
        }
    }
}

let app = NSApplication.shared
app.setActivationPolicy(.accessory)
let place = NSScreen.main!.frame
let window = NSWindow(
    contentRect: place, styleMask: .borderless, backing: .buffered, defer: false)
window.contentView = Colours(frame: place)
window.ignoresMouseEvents = true
window.orderFrontRegardless()
app.run()
