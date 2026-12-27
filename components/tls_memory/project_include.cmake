# mbedTLS copies what it encrypts and decrypts, in case another party shares that memory. A TLS record of 16 KB then takes
# 48 KB, more than there is, and downloads over HTTPS fail. Nobody shares memory here. ESP-IDF has no setting for this.
#
# The option's description says that input and output may then not overlap, but TLS does decrypt in place. mbedTLS runs its
# own tests with this option, and the AES-GCM driver of ESP-IDF allows it (esp_aes_gcm_update).
add_compile_definitions(MBEDTLS_PSA_ASSUME_EXCLUSIVE_BUFFERS)
