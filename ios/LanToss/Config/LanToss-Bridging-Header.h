#ifdef __cplusplus
extern "C" {
#endif

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

int32_t lantoss_ios_start(const char *config_dir,
                          const char *download_dir,
                          const char *alias,
                          const char *device_type,
                          uint16_t api_port,
                          uint16_t ui_port,
                          char *out_err,
                          size_t out_err_len);
void lantoss_ios_stop(void);
bool lantoss_ios_note_peer(const char *id,
                           const char *alias,
                           const char *device_type,
                           const char *fingerprint,
                           uint16_t port,
                           const char *ip);
char *lantoss_ios_local_info(void);
void lantoss_ios_free_string(char *ptr);

#ifdef __cplusplus
}
#endif
