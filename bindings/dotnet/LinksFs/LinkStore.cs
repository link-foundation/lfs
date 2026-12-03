namespace LinksFs;

/// <summary>Access to the doublets store embedded in the volume.</summary>
public sealed class LinkStore
{
    private readonly Volume volume;

    internal LinkStore(Volume volume) => this.volume = volume;

    public ulong Create(ulong source, ulong target) => volume.Get<ulong>(Op.LinkCreate, new { source, target });
    public void Update(ulong index, ulong source, ulong target) => volume.Call(Op.LinkUpdate, new { index, source, target });
    public void Delete(ulong index) => volume.Call(Op.LinkDelete, new { index });
    public Link Get(ulong index) => volume.Get<Link>(Op.LinkGet, new { index });
    public ulong Count(LinkQuery? query = null) => volume.Get<ulong>(Op.LinkCount, query ?? new LinkQuery());

    /// <summary>Enumerates matching links in index order. Keep the store unchanged while iterating.</summary>
    public IEnumerable<Link> Each(LinkQuery? query = null)
    {
        query ??= new LinkQuery();
        ulong? after = 0;
        do
        {
            var page = volume.Get<Page>(Op.LinkPage, new
            {
                query.Index, query.Source, query.Target, after, limit = 256u
            });
            foreach (Link entry in page.Entries) yield return entry;
            after = page.NextCookie;
        } while (after.HasValue);
    }

    private sealed record Page(Link[] Entries, ulong? NextCookie);
}
