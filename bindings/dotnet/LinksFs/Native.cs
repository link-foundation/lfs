using System.Globalization;
using System.Runtime.InteropServices;
using System.Text;
using System.Text.Json;
using System.Text.Json.Serialization;
using Microsoft.Win32.SafeHandles;

namespace LinksFs;

internal enum Op : uint
{
    Format = 1, Open, Close, Commit, Stats, Image, Lookup, Getattr, Setattr, Mkdir, Create,
    Read, Write, Readdir, Rename, Unlink, Rmdir, LinkCreate, LinkUpdate, LinkDelete,
    LinkGet, LinkCount, Abandon, LinkPage
}

internal static class Native
{
    private const string Library = "links_fs";
    private static readonly JsonSerializerOptions Json = new(JsonSerializerDefaults.Web)
    {
        Converters = { new DecimalUInt64(), new DecimalInt64(), new JsonStringEnumConverter<FileKind>() }
    };

    static Native()
    {
        if (Version() != 1 || RootIno() != Volume.RootIno)
            throw new InvalidOperationException("Unsupported native LinksFs ABI");
    }

    [DllImport(Library, EntryPoint = "lfs_v1_version", ExactSpelling = true, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint Version();

    [DllImport(Library, EntryPoint = "lfs_v1_root_ino", ExactSpelling = true, CallingConvention = CallingConvention.Cdecl)]
    private static extern ulong RootIno();

    [DllImport(Library, EntryPoint = "lfs_v1_call", ExactSpelling = true, CallingConvention = CallingConvention.Cdecl)]
    private static extern unsafe Status Invoke(Op op, uint handle, byte* args, nuint argsLen, byte* data, nuint dataLen);

    [DllImport(Library, EntryPoint = "lfs_v1_output_ptr", ExactSpelling = true, CallingConvention = CallingConvention.Cdecl)]
    private static extern unsafe byte* Output();

    [DllImport(Library, EntryPoint = "lfs_v1_output_len", ExactSpelling = true, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint OutputLength();

    [DllImport(Library, EntryPoint = "lfs_v1_clear_output", ExactSpelling = true, CallingConvention = CallingConvention.Cdecl)]
    private static extern void ClearOutput();

    internal static unsafe byte[] Call(Op op, uint handle, object? request = null, ReadOnlySpan<byte> data = default)
    {
        byte[]? args = request is null ? null : JsonSerializer.SerializeToUtf8Bytes(request, Json);
        fixed (byte* argsPtr = args)
        fixed (byte* dataPtr = data)
        {
            Status status = Invoke(op, handle, argsPtr, (nuint)(args?.Length ?? 0), dataPtr, (nuint)data.Length);
            try
            {
                var response = new ReadOnlySpan<byte>(Output(), checked((int)OutputLength()));
                if (status != Status.Ok)
                    throw new LinksFsException(status, Encoding.UTF8.GetString(response));
                return response.ToArray();
            }
            finally
            {
                ClearOutput();
            }
        }
    }

    internal static T Decode<T>(byte[] value) =>
        JsonSerializer.Deserialize<T>(value, Json) ?? throw new InvalidDataException("Null LinksFs response");

    internal static unsafe bool Abandon(uint handle)
    {
        Status status = Invoke(Op.Abandon, handle, null, 0, null, 0);
        ClearOutput();
        return status == Status.Ok;
    }

    private sealed class DecimalUInt64 : JsonConverter<ulong>
    {
        public override ulong Read(ref Utf8JsonReader reader, Type type, JsonSerializerOptions options) =>
            ulong.Parse(reader.GetString()!, CultureInfo.InvariantCulture);
        public override void Write(Utf8JsonWriter writer, ulong value, JsonSerializerOptions options) =>
            writer.WriteStringValue(value.ToString(CultureInfo.InvariantCulture));
    }

    private sealed class DecimalInt64 : JsonConverter<long>
    {
        public override long Read(ref Utf8JsonReader reader, Type type, JsonSerializerOptions options) =>
            long.Parse(reader.GetString()!, CultureInfo.InvariantCulture);
        public override void Write(Utf8JsonWriter writer, long value, JsonSerializerOptions options) =>
            writer.WriteStringValue(value.ToString(CultureInfo.InvariantCulture));
    }
}

internal sealed class VolumeHandle : SafeHandleZeroOrMinusOneIsInvalid
{
    internal VolumeHandle(uint handle) : base(ownsHandle: true) => SetHandle((nint)handle);

    internal uint Id => unchecked((uint)handle);
    protected override bool ReleaseHandle() => Native.Abandon(Id);
}
