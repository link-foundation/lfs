namespace LinksFs;

/// <summary>A volume image. Close or dispose it to commit pending changes and release its device.</summary>
public sealed class Volume : IDisposable
{
    public const ulong RootIno = 1;
    private readonly VolumeHandle handle;
    private readonly object gate = new();

    private Volume(uint id)
    {
        handle = new VolumeHandle(id);
        Links = new LinkStore(this);
    }

    public LinkStore Links { get; }

    /// <summary>Formats a new memory image of the specified byte size.</summary>
    public static Volume Format(ulong size, FormatOptions? options = null, string label = "") =>
        FormatDevice(null, size, options, label);

    /// <summary>Creates or replaces a host file under an exclusive lock.</summary>
    public static Volume Format(string path, ulong size, FormatOptions? options = null, string label = "") =>
        FormatDevice(path ?? throw new ArgumentNullException(nameof(path)), size, options, label);

    private static Volume FormatDevice(string? path, ulong size, FormatOptions? options, string label)
    {
        options ??= new FormatOptions();
        return new Volume(Native.Decode<uint>(Native.Call(Op.Format, 0, new
        {
            path, size, label, options.BlockSize, options.Layout, options.NameEncoding,
            options.JournalBlocks, options.Uid, options.Gid
        })));
    }

    /// <summary>Opens a copy of the memory image.</summary>
    public static Volume Open(ReadOnlySpan<byte> image, bool writable = false,
        IReadOnlyDictionary<string, string>? overrides = null) =>
        OpenDevice(null, image, writable, overrides);

    /// <summary>Opens a host file with a shared reader lock or exclusive writer lock.</summary>
    public static Volume Open(string path, bool writable = false, IReadOnlyDictionary<string, string>? overrides = null) =>
        OpenDevice(path ?? throw new ArgumentNullException(nameof(path)), default, writable, overrides);

    private static Volume OpenDevice(string? path, ReadOnlySpan<byte> image, bool writable,
        IReadOnlyDictionary<string, string>? overrides)
    {
        overrides ??= new Dictionary<string, string>();
        return new Volume(Native.Decode<uint>(Native.Call(Op.Open, 0, new { path, writable, overrides }, image)));
    }

    internal byte[] Call(Op op, object? request = null, ReadOnlySpan<byte> data = default)
    {
        lock (gate)
        {
            ObjectDisposedException.ThrowIf(handle.IsClosed, this);
            byte[] result = Native.Call(op, handle.Id, request, data);
            // Keep the SafeHandle alive through the P/Invoke and response copy.
            GC.KeepAlive(handle);
            return result;
        }
    }

    internal T Get<T>(Op op, object? request = null) => Native.Decode<T>(Call(op, request));

    /// <summary>Commits pending changes and releases the volume's device.</summary>
    public void Close()
    {
        lock (gate)
        {
            if (handle.IsClosed) return;
            Native.Call(Op.Close, handle.Id);
            handle.SetHandleAsInvalid();
        }
    }

    public void Dispose() => Close();

    public void Commit() => Call(Op.Commit);
    public VolumeStats Stats() => Get<VolumeStats>(Op.Stats);

    /// <summary>Returns a copy of the current memory device. Commit first to include pending changes.</summary>
    public byte[] Image() => Call(Op.Image);

    public ulong Lookup(ulong parent, string name) => Get<ulong>(Op.Lookup, new { parent, name });
    public Attributes Getattr(ulong ino) => Get<Attributes>(Op.Getattr, new { ino });
    public Attributes Setattr(ulong ino, AttributeChanges changes) =>
        Get<Attributes>(Op.Setattr, new { ino, changes.Size, changes.Mode, changes.Atime, changes.Mtime });

    public ulong Mkdir(ulong parent, string name, ushort mode = 493) =>
        Get<ulong>(Op.Mkdir, new { parent, name, mode });
    public ulong Create(ulong parent, string name, ushort mode = 420) =>
        Get<ulong>(Op.Create, new { parent, name, mode });

    public byte[] Read(ulong ino, ulong offset, uint len) => Call(Op.Read, new { ino, offset, len });
    public uint Write(ulong ino, ulong offset, ReadOnlySpan<byte> bytes) =>
        checked((uint)Native.Decode<ulong>(Call(Op.Write, new { ino, offset }, bytes)));

    /// <summary>Lists a page of entries. Use cookie zero for the first page.</summary>
    public DirectoryPage Readdir(ulong ino, ulong cookie = 0, uint limit = 256) =>
        Get<DirectoryPage>(Op.Readdir, new { ino, cookie, limit });

    public void Rename(ulong parent, string name, ulong newParent, string newName) =>
        Call(Op.Rename, new { parent, name, newParent, newName });
    public void Unlink(ulong parent, string name) => Call(Op.Unlink, new { parent, name });
    public void Rmdir(ulong parent, string name) => Call(Op.Rmdir, new { parent, name });
}
