using LinksFs;
using System.Globalization;
using System.Text.Json;

static void Equal<T>(T actual, T expected)
{
    if (!EqualityComparer<T>.Default.Equals(actual, expected))
        throw new Exception($"Expected {expected}, received {actual}");
}

static void Rejects(Status status, Action action)
{
    try { action(); }
    catch (LinksFsException error)
    {
        Equal(error.Status, status);
        if (error.Message.Length == 0) throw new Exception("Missing LinksFs error message");
        return;
    }
    throw new Exception($"Expected LinksFs status {status}");
}

var f = JsonSerializer.Deserialize<Fixture>(File.ReadAllText(args[0]), new JsonSerializerOptions(JsonSerializerDefaults.Web))!;
var options = new FormatOptions(f.BlockSize, f.Layout, f.NameEncoding);
ulong endpoint = ulong.Parse(f.Endpoint, CultureInfo.InvariantCulture);
ulong temp = ulong.Parse(f.TemporaryEndpoint, CultureInfo.InvariantCulture);
long atime = long.Parse(f.Atime, CultureInfo.InvariantCulture);
long mtime = long.Parse(f.Mtime, CultureInfo.InvariantCulture);
byte[] payload = f.Payload.Select(n => (byte)n).ToArray();

void Write(Volume v)
{
    Equal(v.Stats().BlockSize, f.BlockSize);
    ulong dir = v.Mkdir(Volume.RootIno, f.Dir);
    v.Mkdir(Volume.RootIno, f.Extra);
    v.Rmdir(Volume.RootIno, f.Extra);
    ulong ino = v.Create(dir, f.File);
    Rejects(Status.Exists, () => v.Create(dir, f.File));
    Equal(v.Write(ino, f.Offset, payload), (uint)payload.Length);
    v.Setattr(ino, new AttributeChanges(Mode: f.FileMode, Atime: atime, Mtime: mtime));
    v.Rename(dir, f.File, dir, f.Renamed);
    ulong extra = v.Create(dir, f.Extra);
    Rejects(Status.NotEmpty, () => v.Rmdir(Volume.RootIno, f.Dir));
    var first = v.Readdir(dir, 0, 1);
    var second = v.Readdir(dir, first.NextCookie!.Value, 1);
    Equal(second.NextCookie, null);
    if (!new[] { first.Entries.Single().Ino, second.Entries.Single().Ino }.Order().SequenceEqual(new[] { ino, extra }.Order()))
        throw new Exception("Incorrect directory pagination");
    v.Setattr(extra, new AttributeChanges(Size: 9));
    Equal(v.Getattr(extra).Size, 9UL);
    v.Unlink(dir, f.Extra);
    ulong link = v.Links.Create(0, temp);
    v.Links.Update(link, 0, endpoint);
    Equal(v.Links.Get(link).Target, endpoint);
    Rejects(Status.Exists, () => v.Links.Create(0, endpoint));
    ulong deleted = v.Links.Create(temp, endpoint);
    v.Links.Delete(deleted);
    Rejects(Status.NotFound, () => v.Links.Get(deleted));
    v.Commit();
}

void Read(Volume v)
{
    ulong dir = v.Lookup(Volume.RootIno, f.Dir);
    Equal(v.Getattr(dir).Kind, FileKind.Directory);
    ulong ino = v.Lookup(dir, f.Renamed);
    Attributes attr = v.Getattr(ino);
    Equal(attr.Kind, FileKind.File);
    Equal(attr.Mode, f.FileMode);
    Equal(attr.Atime, atime);
    Equal(attr.Mtime, mtime);
    Equal(attr.Size, f.Offset + (ulong)payload.Length);
    if (!v.Read(ino, 0, 1024).SequenceEqual(new byte[f.Offset].Concat(payload)))
        throw new Exception("Unexpected persisted file bytes");
    Equal(v.Read(ino, 900, 12).Length, 0);
    Equal(v.Readdir(dir, 0, 1).Entries.Single().Name, f.Renamed);
    Rejects(Status.NotFound, () => v.Lookup(dir, f.Extra));
    Rejects(Status.NotFound, () => v.Lookup(dir, f.File));
    Rejects(Status.ReadOnly, () => v.Write(ino, 0, payload));
    var targetQuery = new LinkQuery(Target: endpoint);
    Equal(v.Links.Count(targetQuery), (ulong)v.Links.Each(targetQuery).Count());
    var query = new LinkQuery(Source: 0, Target: endpoint);
    Equal(v.Links.Count(query), 1UL);
    Link link = v.Links.Each(query).Single();
    Equal(link.Source, 0UL);
    Equal(link.Target, endpoint);
    Equal(v.Links.Count(new LinkQuery(Index: link.Index, Target: 0)), 0UL);
    Equal(v.Links.Each(new LinkQuery(Index: link.Index)).Single(), link);
}

if (args[1] == "write")
{
    using (var file = Volume.Format(args[2], f.Size, options, f.Label))
    {
        Rejects(Status.InUse, () => Volume.Open(args[2], writable: true));
        Rejects(Status.InUse, () => Volume.Format(args[2], f.Size));
        Write(file);
    }
    using var memory = Volume.Format(f.Size, options, f.Label);
    Write(memory);
    byte[] image = memory.Image();
    File.WriteAllBytes(args[3], image);
    Rejects(Status.CorruptVolume, () => Volume.Open(image.AsSpan(0, 1024)));

    using var small = Volume.Format(256 * 1024);
    ulong inode = small.Create(Volume.RootIno, "full");
    Rejects(Status.NoSpace, () => small.Write(inode, f.Size, new byte[] { 1 }));
    Rejects(Status.CorruptVolume, () => Volume.Open(new byte[] { 0 }));
    Rejects(Status.InvalidArgument, () => Volume.Format(args[2], 1, options));
}
else if (args[1] == "read")
{
    using var file = Volume.Open(args[2], overrides: new Dictionary<string, string> { ["protect-structure"] = "true" });
    using var reader = Volume.Open(args[2]);
    Rejects(Status.InUse, () => Volume.Open(args[2], writable: true));
    await Task.Run(() => Read(file));
    using var memory = Volume.Open(File.ReadAllBytes(args[2]));
    Read(memory);
}
else
{
    throw new Exception("Expected write or read");
}

record Fixture(ulong Size, uint BlockSize, string Layout, string NameEncoding, string Label, string Dir,
    string File, string Renamed, string Extra, uint[] Payload, ulong Offset, ushort FileMode, string Atime,
    string Mtime, string Endpoint, string TemporaryEndpoint);
