package hrmonitor

import (
	"context"
	"errors"
	"math/rand/v2"
	"net/url"
	"sync"
	"time"

	"github.com/coder/websocket"
)

const (
	pingEvery    = 15 * time.Second
	deadAfter    = 40 * time.Second
	patience     = 10 * time.Second
	firstPause   = 500 * time.Millisecond
	longestPause = 30 * time.Second
)

// ErrNotConnected is returned by Signal while there is no connection.
var ErrNotConnected = errors.New("not connected")

// Client follows a heart rate, and connects again whenever the line breaks. Set the functions you need
// before calling Run, which calls them one at a time.
type Client struct {
	// Link is what the dashboard shows for an integration with the SDK protocol for WebSockets.
	Link string
	// Text sends text instead of binary, for proxies and the like that only let text through.
	Text bool

	OnHello   func(Hello)
	OnReading func(Reading)
	// OnIdle is called when nobody is measuring anymore.
	OnIdle func()
	// OnEvent is called when an automation sends something.
	OnEvent        func(Event)
	OnProblem      func(Problem)
	OnConnected    func()
	OnDisconnected func()

	mutex sync.Mutex
	conn  *websocket.Conn
}

// Run stays connected until the context is done, and returns its error. A link that can never work is
// reported right away.
func (c *Client) Run(ctx context.Context) error {
	link, err := url.Parse(c.Link)
	if err != nil || (link.Scheme != "ws" && link.Scheme != "wss") {
		return errors.New("use the link of an integration with the SDK protocol for WebSockets")
	}
	if c.Text {
		query := link.Query()
		query.Set("text", "")
		link.RawQuery = query.Encode()
	}
	pause := firstPause
	for ctx.Err() == nil {
		if c.follow(ctx, link.String()) {
			pause = firstPause
		}
		// Spread out, so that many apps do not come back in the same moment.
		select {
		case <-ctx.Done():
		case <-time.After(time.Duration(float64(pause) * (0.75 + rand.Float64()/2))):
		}
		pause = min(pause*2, longestPause)
	}
	return ctx.Err()
}

// Signal starts the automations that wait for it. It may be called from anywhere.
func (c *Client) Signal(ctx context.Context, name string) error {
	data, err := EncodeSignal(name)
	if err != nil {
		return err
	}
	c.mutex.Lock()
	conn := c.conn
	c.mutex.Unlock()
	if conn == nil {
		return ErrNotConnected
	}
	return c.send(ctx, conn, data)
}

func (c *Client) send(ctx context.Context, conn *websocket.Conn, data []byte) error {
	ctx, cancel := context.WithTimeout(ctx, patience)
	defer cancel()
	if c.Text {
		return conn.Write(ctx, websocket.MessageText, []byte(ToBase91(data)))
	}
	return conn.Write(ctx, websocket.MessageBinary, data)
}

func (c *Client) use(conn *websocket.Conn) {
	c.mutex.Lock()
	c.conn = conn
	c.mutex.Unlock()
}

// follow keeps one connection. It tells whether the server had anything to say.
func (c *Client) follow(ctx context.Context, link string) (heard bool) {
	ctx, cancel := context.WithCancel(ctx)
	defer cancel()
	dialing, stopDialing := context.WithTimeout(ctx, patience)
	defer stopDialing()
	conn, _, err := websocket.Dial(dialing, link, nil)
	if err != nil {
		return false
	}
	defer conn.CloseNow()
	c.use(conn)
	call(c.OnConnected)
	defer func() {
		c.use(nil)
		call(c.OnDisconnected)
	}()

	go func() {
		ticker := time.NewTicker(pingEvery)
		defer ticker.Stop()
		for {
			select {
			case <-ctx.Done():
				return
			case <-ticker.C:
				if c.send(ctx, conn, Ping) != nil {
					cancel()
				}
			}
		}
	}()

	var decoder Decoder
	for {
		reading, stop := context.WithTimeout(ctx, deadAfter)
		kind, data, err := conn.Read(reading)
		stop()
		if err != nil {
			return heard
		}
		heard = true
		if kind == websocket.MessageText {
			data, _ = FromBase91(string(data))
		}
		c.tell(decoder.Decode(data))
	}
}

func (c *Client) tell(message any) {
	switch message := message.(type) {
	case Hello:
		callWith(c.OnHello, message)
	case Reading:
		callWith(c.OnReading, message)
	case Idle:
		call(c.OnIdle)
	case Event:
		callWith(c.OnEvent, message)
	case Problem:
		callWith(c.OnProblem, message)
	}
}

func call(function func()) {
	if function != nil {
		function()
	}
}

func callWith[T any](function func(T), value T) {
	if function != nil {
		function(value)
	}
}
