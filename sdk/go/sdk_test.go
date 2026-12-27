package hrmonitor

import (
	"bytes"
	"context"
	"encoding/hex"
	"encoding/json"
	"errors"
	"net/http"
	"net/http/httptest"
	"os"
	"reflect"
	"slices"
	"strings"
	"testing"
	"time"

	"github.com/coder/websocket"
)

type vector struct {
	Hex     string
	Base91  string
	Message struct {
		Type, Name, Text, Message, Alert string
		Version, BPM, Min, Avg, Max      int
		Percent, Zone                    int
		HRV, Battery                     *int
		DeviceID                         int64  `json:"device_id"`
		AgeMS                            int64  `json:"age_ms"`
		AlertLow                         int    `json:"alert_low"`
		AlertHigh                        int    `json:"alert_high"`
		ZoneName                         string `json:"zone_name"`
		ZoneColor                        string `json:"zone_color"`
		Zones                            struct {
			MaxHR         int `json:"max_hr"`
			Limits        []int
			Colors, Names []string
		}
	}
}

type vectors struct {
	ToApp    []vector `json:"to_app"`
	FromApp  []vector `json:"from_app"`
	Nonsense []string
}

func (v vector) want() any {
	m := v.Message
	switch m.Type {
	case "hello":
		hello := Hello{Version: m.Version, Name: m.Name, AlertLow: m.AlertLow, AlertHigh: m.AlertHigh, MaxHR: m.Zones.MaxHR}
		from := append([]int{0}, m.Zones.Limits...)
		for i := range hello.Zones {
			hello.Zones[i] = Zone{Name: m.Zones.Names[i], Color: m.Zones.Colors[i], From: from[i]}
		}
		return hello
	case "reading":
		return Reading{
			DeviceID: m.DeviceID, BPM: m.BPM, Min: m.Min, Avg: m.Avg, Max: m.Max, Percent: m.Percent, Zone: m.Zone, ZoneName: m.ZoneName,
			ZoneColor: m.ZoneColor, Alert: Alert(m.Alert), AgeMS: m.AgeMS, HRV: m.HRV, Battery: m.Battery,
		}
	case "event":
		return Event{Name: m.Name, Text: m.Text}
	case "error":
		return Problem{Message: m.Message}
	case "pong":
		return Pong{}
	}
	return Idle{}
}

func load(t *testing.T) (all vectors) {
	t.Helper()
	data, err := os.ReadFile("../vectors.json")
	if err == nil {
		err = json.Unmarshal(data, &all)
	}
	if err != nil {
		t.Fatal(err)
	}
	return all
}

func unhex(text string) []byte {
	data, _ := hex.DecodeString(text)
	return data
}

func TestFramesMeanWhatTheServerSays(t *testing.T) {
	all := load(t)
	var decoder Decoder
	for _, one := range all.ToApp {
		// Later versions may add something at the end.
		for _, data := range [][]byte{unhex(one.Hex), append(unhex(one.Hex), 0, 0xff)} {
			if got := decoder.Decode(data); !reflect.DeepEqual(got, one.want()) {
				t.Errorf("got %+v, want %+v", got, one.want())
			}
		}
		if data, err := FromBase91(one.Base91); err != nil || !bytes.Equal(data, unhex(one.Hex)) || ToBase91(data) != one.Base91 {
			t.Errorf("Base91 changes %s", one.Hex)
		}
	}
	signal, err := EncodeSignal("boo")
	if err != nil || !bytes.Equal(signal, unhex(all.FromApp[0].Hex)) || !bytes.Equal(Ping, unhex(all.FromApp[1].Hex)) {
		t.Error("frames to the server are wrong")
	}
}

func TestNonsenseIsSkipped(t *testing.T) {
	all := load(t)
	var decoder Decoder
	if decoder.Decode(unhex(all.ToApp[1].Hex)) != nil {
		t.Error("a reading needs zones")
	}
	decoder.Decode(unhex(all.ToApp[0].Hex))
	for _, one := range all.Nonsense {
		if got := decoder.Decode(unhex(one)); got != nil {
			t.Errorf("%q became %+v", one, got)
		}
	}
	for _, name := range []string{"", "No spaces", "a b", strings.Repeat("x", 33)} {
		if _, err := EncodeSignal(name); err == nil {
			t.Errorf("%q is no name", name)
		}
	}
	if _, err := FromBase91("'"); err == nil {
		t.Error("that was not Base91")
	}
}

func TestABrokenLineComesBack(t *testing.T) {
	all := load(t)
	heard := make(chan []byte, 2)
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		conn, err := websocket.Accept(w, r, nil)
		if err != nil {
			return
		}
		defer conn.CloseNow()
		for _, one := range all.ToApp[:2] {
			_ = conn.Write(r.Context(), websocket.MessageBinary, unhex(one.Hex))
		}
		_, data, _ := conn.Read(r.Context())
		heard <- data
	}))
	defer server.Close()

	ctx, cancel := context.WithTimeout(context.Background(), 10*time.Second)
	defer cancel()
	var seen []string
	client := &Client{Link: strings.Replace(server.URL, "http", "ws", 1)}
	if err := client.Signal(ctx, "boo"); !errors.Is(err, ErrNotConnected) {
		t.Error(err)
	}
	client.OnConnected = func() { seen = append(seen, "connected") }
	client.OnReading = func(Reading) {
		seen = append(seen, "reading")
		if err := client.Signal(ctx, "boo"); err != nil {
			t.Error(err)
		}
		if len(seen) == 5 {
			<-heard
			cancel()
		}
	}
	client.OnDisconnected = func() { seen = append(seen, "disconnected") }
	if err := client.Run(ctx); !errors.Is(err, context.Canceled) {
		t.Error(err)
	}
	if want := []string{"connected", "reading", "disconnected", "connected", "reading", "disconnected"}; !slices.Equal(seen, want) {
		t.Error(seen)
	}
}
