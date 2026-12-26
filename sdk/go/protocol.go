// Package hrmonitor follows a heart rate from Open HR Monitor, live.
package hrmonitor

import (
	"encoding/hex"
	"errors"
	"strings"
	"unicode/utf8"
)

// Zone is one of the five effort zones.
type Zone struct {
	Name string
	// Color looks like "#2fae8f".
	Color string
	// From is the percentage of the maximum heart rate at which the zone begins.
	From int
}

// Hello has the zones and limits. It comes first after connecting, and again when they change.
type Hello struct {
	Version int
	// Name is what the owner called this integration.
	Name string
	// AlertLow and AlertHigh are limits in BPM, or 0 when they are off.
	AlertLow, AlertHigh int
	MaxHR               int
	// Zones are sorted from the easiest to the hardest.
	Zones [5]Zone
}

// Alert tells whether a heart rate is beyond one of the limits.
type Alert string

const (
	AlertNone Alert = ""
	AlertLow  Alert = "low"
	AlertHigh Alert = "high"
)

// Reading is a heart rate with everything worked out.
type Reading struct {
	DeviceID int64
	BPM      int
	// Min, Avg and Max go back to when the measurement began.
	Min, Avg, Max int
	// Percent of the maximum heart rate.
	Percent int
	// Zone goes from 1 (easiest) to 5 (hardest).
	Zone      int
	ZoneName  string
	ZoneColor string
	Alert     Alert
	// AgeMS is how old it was when it was sent.
	AgeMS int64
	// HRV is the heart rate variability in milliseconds, or nil if the sensor cannot tell.
	HRV *int
	// Battery is in percent, or nil if the device cannot tell.
	Battery *int
}

// Idle means that nobody is measuring.
type Idle struct{}

// Event is something that an automation sent.
type Event struct{ Name, Text string }

// Problem is what the server did not like. The connection stays open.
type Problem struct{ Message string }

// Pong is the answer to a ping.
type Pong struct{}

const (
	kindHello   = 0x01
	kindReading = 0x02
	kindIdle    = 0x03
	kindEvent   = 0x04
	kindError   = 0x05
	kindPong    = 0x06
	kindSignal  = 0x11
	kindPing    = 0x12
)

// Ping is the frame that asks for a Pong.
var Ping = []byte{kindPing}

// ErrSignalName is returned for signals that cannot be called that.
var ErrSignalName = errors.New("a signal needs a name of up to 32 lowercase letters, digits, dashes and underscores")

// EncodeSignal returns the frame that starts the automations waiting for this signal.
func EncodeSignal(name string) ([]byte, error) {
	const allowed = "abcdefghijklmnopqrstuvwxyz0123456789-_"
	if len(name) == 0 || len(name) > 32 || strings.Trim(name, allowed) != "" {
		return nil, ErrSignalName
	}
	return append([]byte{kindSignal, byte(len(name))}, name...), nil
}

// frame reads values one after the other. After the first mistake, everything is zero.
type frame struct {
	rest   []byte
	failed bool
}

func (f *frame) take(size uint64) []byte {
	if f.failed || size > uint64(len(f.rest)) {
		f.failed = true
		return nil
	}
	part := f.rest[:size]
	f.rest = f.rest[size:]
	return part
}

func (f *frame) byte() byte {
	if part := f.take(1); part != nil {
		return part[0]
	}
	return 0
}

func (f *frame) number() uint64 {
	var value uint64
	for shift := 0; shift < 63; shift += 7 {
		part := f.byte()
		value |= uint64(part&0x7f) << shift
		if part < 0x80 {
			return value
		}
	}
	f.failed = true
	return 0
}

func (f *frame) int() int { return int(f.number()) }

func (f *frame) text() string {
	part := f.take(f.number())
	if !utf8.Valid(part) {
		f.failed = true
	}
	return string(part)
}

// Decoder reads frames. Keep one per connection, because readings refer to the zones that came before
// them.
type Decoder struct{ hello *Hello }

// Decode returns a Hello, Reading, Idle, Event, Problem or Pong. It returns nil for frames that are damaged
// or from the future. Those are fine to skip.
func (d *Decoder) Decode(data []byte) any {
	f := &frame{rest: data}
	message := d.read(f)
	if f.failed {
		return nil
	}
	if hello, ok := message.(Hello); ok {
		d.hello = &hello
	}
	return message
}

func (d *Decoder) read(f *frame) any {
	switch f.byte() {
	case kindHello:
		hello := Hello{Version: f.int(), Name: f.text(), AlertLow: f.int(), AlertHigh: f.int(), MaxHR: f.int()}
		for i := 1; i < 5; i++ {
			hello.Zones[i].From = f.int()
		}
		for i := range hello.Zones {
			hello.Zones[i].Color = "#" + hex.EncodeToString(f.take(3))
		}
		for i := range hello.Zones {
			hello.Zones[i].Name = f.text()
		}
		return hello
	case kindReading:
		flags := f.byte()
		zone := int(flags >> 4)
		if d.hello == nil || zone < 1 || zone > 5 {
			return nil
		}
		reading := Reading{
			DeviceID: int64(f.number()), BPM: f.int(), Min: f.int(), Avg: f.int(), Max: f.int(), AgeMS: int64(f.number()),
			Zone: zone, ZoneName: d.hello.Zones[zone-1].Name, ZoneColor: d.hello.Zones[zone-1].Color,
			Alert: [...]Alert{AlertNone, AlertLow, AlertHigh, AlertNone}[flags&3],
		}
		reading.Percent = (reading.BPM*100 + d.hello.MaxHR/2) / max(d.hello.MaxHR, 1)
		if flags&4 != 0 {
			hrv := f.int()
			reading.HRV = &hrv
		}
		if flags&8 != 0 {
			battery := f.int()
			reading.Battery = &battery
		}
		return reading
	case kindIdle:
		return Idle{}
	case kindEvent:
		return Event{Name: f.text(), Text: f.text()}
	case kindError:
		return Problem{Message: f.text()}
	case kindPong:
		return Pong{}
	}
	return nil
}
