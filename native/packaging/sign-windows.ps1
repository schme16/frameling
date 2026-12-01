# Signs one file with the certificate the workflow put in PFX_PATH (password in WIN_CSC_KEY_PASSWORD). Used by windows.sh for the
# program and the installer. A self-signed certificate comes back "UnknownError" (it is signed, just not by someone Windows trusts),
# which is the same as Electron's Windows build and is fine; anything else that isn't Valid stops the build.
param([Parameter(Mandatory = $true)][string]$Path)
$cert = [System.Security.Cryptography.X509Certificates.X509Certificate2]::new($env:PFX_PATH, $env:WIN_CSC_KEY_PASSWORD)
$result = Set-AuthenticodeSignature -FilePath $Path -Certificate $cert -HashAlgorithm SHA256 -TimestampServer 'http://timestamp.digicert.com'
if ($result.Status -ne 'Valid' -and $result.Status -ne 'UnknownError') {
    Write-Error "Signing $Path failed: $($result.Status) $($result.StatusMessage)"
    exit 1
}
Write-Output "Signed $Path ($($result.Status))"
