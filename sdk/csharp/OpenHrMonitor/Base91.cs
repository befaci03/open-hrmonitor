using System.Text;

namespace OpenHrMonitor;

/// <summary>Turns frames into text, for what lies in between and only lets text through.</summary>
public static class Base91
{
    private const string Alphabet = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789!#$%&()*+,./:;<=>?@[]^_`{|}~\"";

    /// <summary>From bytes to text.</summary>
    public static string Encode(ReadOnlySpan<byte> data)
    {
        var text = new StringBuilder(data.Length * 5 / 4 + 2);
        var (queue, bits) = (0, 0);
        foreach (var part in data)
        {
            queue |= part << bits;
            bits += 8;
            if (bits <= 13) continue;
            var size = (queue & 8191) > 88 ? 13 : 14;
            var value = queue & ((1 << size) - 1);
            queue >>= size;
            bits -= size;
            text.Append(Alphabet[value % 91]).Append(Alphabet[value / 91]);
        }
        if (bits > 0)
        {
            text.Append(Alphabet[queue % 91]);
            if (bits > 7 || queue > 90) text.Append(Alphabet[queue / 91]);
        }
        return text.ToString();
    }

    /// <summary>From text to bytes.</summary>
    /// <exception cref="FormatException">That is not Base91.</exception>
    public static byte[] Decode(string text)
    {
        ArgumentNullException.ThrowIfNull(text);
        var data = new List<byte>(text.Length);
        var (queue, bits, low) = (0, 0, -1);
        foreach (var letter in text)
        {
            var digit = Alphabet.IndexOf(letter);
            if (digit < 0) throw new FormatException("That is not Base91.");
            if (low < 0)
            {
                low = digit;
                continue;
            }
            var value = low + digit * 91;
            low = -1;
            queue |= value << bits;
            for (bits += (value & 8191) > 88 ? 13 : 14; bits > 7; bits -= 8)
            {
                data.Add((byte)queue);
                queue >>= 8;
            }
        }
        if (low >= 0) data.Add((byte)(queue | low << bits));
        return [.. data];
    }
}
