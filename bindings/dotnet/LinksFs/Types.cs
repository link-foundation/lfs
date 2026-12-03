namespace LinksFs;

/// <summary>Stable status codes shared by the .NET, JavaScript and C APIs.</summary>
public enum Status
{
    Ok = 0, NotFound = 1, Exists = 2, NotEmpty = 3, NoSpace = 4, InUse = 5,
    InvalidArgument = 6, CorruptVolume = 7, ReadOnly = 8, NotDirectory = 9,
    IsDirectory = 10, Unsupported = 11, Io = 12, NameTooLong = 13, Internal = 14
}

public sealed class LinksFsException(Status status, string message) : IOException(message)
{
    public Status Status { get; } = status;
}

/// <summary>Options fixed at format time. Null fields use the Rust defaults.</summary>
public sealed record FormatOptions(uint? BlockSize = null, string? Layout = null,
    string? NameEncoding = null, ulong? JournalBlocks = null, uint? Uid = null, uint? Gid = null);

public enum FileKind { File, Directory, Symlink }

/// <summary>Inode attributes. Times are signed nanoseconds since the Unix epoch.</summary>
public sealed record Attributes(ulong Ino, FileKind Kind, ulong Size, ushort Mode, long Atime, long Mtime, long Ctime);

/// <summary>Null fields keep their current values.</summary>
public sealed record AttributeChanges(ulong? Size = null, ushort? Mode = null, long? Atime = null, long? Mtime = null);

public sealed record VolumeStats(uint BlockSize, ulong Blocks, ulong Free, ulong LargestFree, ulong Files, ulong Links);

public sealed record DirectoryEntry(ulong Ino, FileKind Kind, string Name);

public sealed record DirectoryPage(IReadOnlyList<DirectoryEntry> Entries, ulong? NextCookie);

public sealed record Link(ulong Index, ulong Source, ulong Target);

/// <summary>Null fields match any value. Zero matches the literal null endpoint.</summary>
public sealed record LinkQuery(ulong? Index = null, ulong? Source = null, ulong? Target = null);
