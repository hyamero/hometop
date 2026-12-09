// Reads Apple Silicon temperature sensors through IOKit's HID event system, which needs no sudo.
// These IOHIDEventSystemClient calls are private API, so they are looked up at run time.
import Foundation

typealias CreateClient = @convention(c) (CFAllocator?) -> Unmanaged<AnyObject>?
typealias SetMatching = @convention(c) (AnyObject, CFDictionary) -> Int32
typealias CopyServices = @convention(c) (AnyObject) -> Unmanaged<CFArray>?
typealias CopyProperty = @convention(c) (AnyObject, CFString) -> Unmanaged<AnyObject>?
typealias CopyEvent = @convention(c) (AnyObject, Int64, Int32, Int64) -> Unmanaged<AnyObject>?
typealias FloatValue = @convention(c) (AnyObject, Int32) -> Double

let temperatureEvent: Int64 = 15
let temperatureField = Int32(temperatureEvent << 16)

guard let iokit = dlopen("/System/Library/Frameworks/IOKit.framework/IOKit", RTLD_NOW) else { exit(1) }
func symbol<T>(_ name: String) -> T? {
  guard let pointer = dlsym(iokit, name) else { return nil }
  return unsafeBitCast(pointer, to: T.self)
}
guard
  let createClient: CreateClient = symbol("IOHIDEventSystemClientCreate"),
  let setMatching: SetMatching = symbol("IOHIDEventSystemClientSetMatching"),
  let copyServices: CopyServices = symbol("IOHIDEventSystemClientCopyServices"),
  let copyProperty: CopyProperty = symbol("IOHIDServiceClientCopyProperty"),
  let copyEvent: CopyEvent = symbol("IOHIDServiceClientCopyEvent"),
  let floatValue: FloatValue = symbol("IOHIDEventGetFloatValue"),
  let client = createClient(kCFAllocatorDefault)?.takeRetainedValue()
else { exit(1) }
_ = setMatching(client, ["PrimaryUsagePage": 0xff00, "PrimaryUsage": 5] as CFDictionary)

func readings() -> [(String, Double)] {
  let services = (copyServices(client)?.takeRetainedValue() as? [AnyObject]) ?? []
  return services.compactMap { service in
    guard
      let name = copyProperty(service, "Product" as CFString)?.takeRetainedValue() as? String,
      let event = copyEvent(service, temperatureEvent, 0, 0)?.takeRetainedValue()
    else { return nil }
    let value = floatValue(event, temperatureField)
    return value > 0 && value < 130 ? (name, value) : nil
  }
}

func json(_ value: Double?) -> String { value.map { String(format: "%.1f", $0) } ?? "null" }

let intervalMs = Double(CommandLine.arguments.dropFirst().first ?? "") ?? 2000
setvbuf(stdout, nil, _IOLBF, 0)
while true {
  let all = readings()
  let cpu = all.filter { $0.0.contains("tdie") || $0.0.contains("MTR Temp") }.map { $0.1 }
  let ssd = all.filter { $0.0.hasPrefix("NAND") }.map { $0.1 }.max()
  let battery = all.filter { $0.0.lowercased().contains("battery") }.map { $0.1 }
  let cpuJson = cpu.isEmpty ? "null" : "{\"mean\":\(json(cpu.reduce(0, +) / Double(cpu.count))),\"max\":\(json(cpu.max()))}"
  let batteryMean = battery.isEmpty ? nil : battery.reduce(0, +) / Double(battery.count)
  print("{\"cpu\":\(cpuJson),\"ssd\":\(json(ssd)),\"battery\":\(json(batteryMean))}")
  Thread.sleep(forTimeInterval: intervalMs / 1000)
}
