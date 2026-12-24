// A graphics driver that only remembers what it was told, for tests/facet/hardware.cpp.
#pragma once
#include <QString>
#include <cstdint>
#include <memory>
#include <vector>

namespace KWin
{
struct DrmGpu
{
};
struct DrmObject
{
    DrmGpu *gpu() const { return nullptr; }
};
struct DrmProperty
{
    int id = 0;
    DrmObject *drmObject() const
    {
        static DrmObject object;
        return &object;
    }
};
template<typename Enum>
struct DrmEnumProperty : DrmProperty
{
    uint32_t known = 0;
    bool hasEnum(Enum value) const { return known >> int(value) & 1; }
};
struct DrmBlob
{
    std::vector<uint8_t> data;
    static std::shared_ptr<DrmBlob> create(DrmGpu *, const void *data, size_t size)
    {
        const auto bytes = static_cast<const uint8_t *>(data);
        return std::make_shared<DrmBlob>(std::vector(bytes, bytes + size));
    }
};
struct DrmAtomicCommit
{
    explicit DrmAtomicCommit(DrmGpu *) { }
    struct Entry
    {
        int property;
        uint64_t value;
        std::vector<uint8_t> data;
        bool operator==(const Entry &) const = default;
    };
    std::vector<Entry> entries;

    DrmGpu *gpu() const { return nullptr; }
    void addProperty(const DrmProperty &property, uint64_t value) { entries.push_back({property.id, value, {}}); }
    void addBlob(const DrmProperty &property, const std::shared_ptr<DrmBlob> &blob) { entries.push_back({property.id, blob != nullptr, blob ? blob->data : std::vector<uint8_t>()}); }
    template<typename Enum>
    void addEnum(const DrmEnumProperty<Enum> &property, Enum value) { entries.push_back({property.id, uint64_t(value), {}}); }
    void merge(const DrmAtomicCommit *other) { entries.insert(entries.end(), other->entries.begin(), other->entries.end()); }
};
}
