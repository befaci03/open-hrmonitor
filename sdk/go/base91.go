package hrmonitor

import (
	"errors"
	"strings"
)

const alphabet = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789!#$%&()*+,./:;<=>?@[]^_`{|}~\""

// ToBase91 turns a frame into text, for what lies in between and only lets text through.
func ToBase91(data []byte) string {
	var text strings.Builder
	var queue uint32
	bits := 0
	for _, part := range data {
		queue |= uint32(part) << bits
		bits += 8
		if bits > 13 {
			size := 14
			if queue&8191 > 88 {
				size = 13
			}
			value := queue & (1<<size - 1)
			queue >>= size
			bits -= size
			text.WriteByte(alphabet[value%91])
			text.WriteByte(alphabet[value/91])
		}
	}
	if bits > 0 {
		text.WriteByte(alphabet[queue%91])
		if bits > 7 || queue > 90 {
			text.WriteByte(alphabet[queue/91])
		}
	}
	return text.String()
}

// FromBase91 is the way back.
func FromBase91(text string) ([]byte, error) {
	data := make([]byte, 0, len(text))
	var queue uint32
	bits, low := 0, -1
	for i := range len(text) {
		digit := strings.IndexByte(alphabet, text[i])
		if digit < 0 {
			return nil, errors.New("that is not Base91")
		}
		if low < 0 {
			low = digit
			continue
		}
		value := uint32(low + digit*91)
		low = -1
		queue |= value << bits
		if value&8191 > 88 {
			bits += 13
		} else {
			bits += 14
		}
		for ; bits > 7; bits -= 8 {
			data = append(data, byte(queue))
			queue >>= 8
		}
	}
	if low >= 0 {
		data = append(data, byte(queue|uint32(low)<<bits))
	}
	return data, nil
}
