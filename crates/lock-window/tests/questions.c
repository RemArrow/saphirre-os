// Test module for PAM. Its arguments say what it does, one after the other. pam_unix still checks the passwords.
#include <security/pam_modules.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

static const struct pam_message says[] = {
    {PAM_TEXT_INFO, "Two questions"}, {PAM_PROMPT_ECHO_ON, "Place?"}, {PAM_PROMPT_ECHO_OFF, "PIN?"}, {PAM_ERROR_MSG, "A warning"},
    {PAM_TEXT_INFO, "Your finger, please"}, {PAM_ERROR_MSG, "Schlüssel \xff fehlt"},
};

static int talk(pam_handle_t *pam, int first, int count, struct pam_response **answers)
{
    const struct pam_conv *with;
    if (pam_get_item(pam, PAM_CONV, (const void **)&with) != PAM_SUCCESS) return PAM_SYSTEM_ERR;
    const struct pam_message *messages[4];
    for (int i = 0; i < count; ++i) messages[i] = says + first + i;
    *answers = NULL;
    return with->conv(count, messages, answers, with->appdata_ptr);
}

int pam_sm_authenticate(pam_handle_t *pam, int flags, int argc, const char **argv)
{
    struct pam_response *answers;
    for (int i = 0; i < argc; ++i) {
        if (!strcmp(argv[i], "slow")) usleep(500000);
        else if (!strcmp(argv[i], "unavailable")) return PAM_AUTHINFO_UNAVAIL;
        else if (!strcmp(argv[i], "crash")) abort();
        // Only a message, no question. It works once this file is there.
        else if (!strcmp(argv[i], "error") || !strcmp(argv[i], "finger")) {
            talk(pam, *argv[i] == 'e' ? 5 : 4, 1, &answers);
            free(answers);
            usleep(*argv[i] == 'e' ? 0 : 300000);
            return access("/run/fine", F_OK) ? PAM_AUTH_ERR : PAM_SUCCESS;
        } else if (!strcmp(argv[i], "two")) {
            if (talk(pam, 0, 4, &answers) != PAM_SUCCESS) return PAM_CONV_ERR;
            int right = answers[1].resp && !strcmp(answers[1].resp, "東京") && answers[2].resp && !strcmp(answers[2].resp, "56");
            for (int k = 0; k < 4; ++k) free(answers[k].resp);
            free(answers);
            if (!right) return PAM_AUTH_ERR;
        }
    }
    return PAM_SUCCESS;
}

int pam_sm_setcred(pam_handle_t *pam, int flags, int argc, const char **argv) { return PAM_SUCCESS; }
