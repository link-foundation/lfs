#ifndef LINKS_FS_V1_H
#define LINKS_FS_V1_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

enum lfs_v1_status {
    LFS_OK = 0, LFS_NOT_FOUND, LFS_EXISTS, LFS_NOT_EMPTY, LFS_NO_SPACE,
    LFS_IN_USE, LFS_INVALID_ARGUMENT, LFS_CORRUPT, LFS_READ_ONLY,
    LFS_NOT_DIRECTORY, LFS_IS_DIRECTORY, LFS_UNSUPPORTED, LFS_IO,
    LFS_NAME_TOO_LONG, LFS_INTERNAL
};

enum lfs_v1_operation {
    LFS_FORMAT = 1, LFS_OPEN, LFS_CLOSE, LFS_COMMIT, LFS_STATS, LFS_IMAGE,
    LFS_LOOKUP, LFS_GETATTR, LFS_SETATTR, LFS_MKDIR, LFS_CREATE, LFS_READ,
    LFS_WRITE, LFS_READDIR, LFS_RENAME, LFS_UNLINK, LFS_RMDIR,
    LFS_LINK_CREATE, LFS_LINK_UPDATE, LFS_LINK_DELETE, LFS_LINK_GET,
    LFS_LINK_COUNT, LFS_ABANDON, LFS_LINK_PAGE
};

uint32_t lfs_v1_version(void);
uint64_t lfs_v1_root_ino(void);

uint8_t *lfs_v1_alloc(size_t len);
void lfs_v1_free(uint8_t *ptr, size_t len);
uint32_t lfs_v1_call(uint32_t operation, uint32_t volume, const uint8_t *request,
                     size_t request_len, const uint8_t *data, size_t data_len);
const uint8_t *lfs_v1_output_ptr(void);
size_t lfs_v1_output_len(void);
void lfs_v1_clear_output(void);

#ifdef __cplusplus
}
#endif

#endif
