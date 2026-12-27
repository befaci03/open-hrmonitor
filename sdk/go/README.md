# open-hrmonitor for Go

Follow a heart rate from [Open HR Monitor](https://github.com/befaci03/open-hrmonitor), live.

```go
package main

import (
	"context"
	"fmt"
	"log"

	hrmonitor "github.com/befaci03/open-hrmonitor/sdk/go"
)

func main() {
	ctx := context.Background()
	heart := &hrmonitor.Client{Link: "ws://localhost:7373/ws/integration/<token>"}
	heart.OnReading = func(r hrmonitor.Reading) { fmt.Printf("%d BPM, %s\n", r.BPM, r.ZoneName) }
	heart.OnIdle = func() { fmt.Println("Nobody is measuring.") }
	heart.OnEvent = func(e hrmonitor.Event) { fmt.Printf("An automation says %s: %s\n", e.Name, e.Text) }

	// Starts the automations that wait for the signal "boo".
	heart.OnConnected = func() { _ = heart.Signal(ctx, "boo") }

	log.Fatal(heart.Run(ctx))
}
```

[How to get the link](https://github.com/befaci03/open-hrmonitor/blob/HEAD/docs/SDK.md#get-a-link)

`Run` connects again whenever the line breaks, until its context is done. `Signal` may be called from any goroutine.
`Text: true` helps where binary messages do not get through.

## Install

```sh
go get github.com/befaci03/open-hrmonitor/sdk/go
```
