// SPDX-FileCopyrightText: 2021 Slava Aseev <nullptrnine@basealt.ru>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: LGPL-2.0-or-later AND GPL-3.0-or-later

//! Passwords on their way over the bus. Most programs agree with us on a key first (Diffie-Hellman), so that nobody who
//! listens or finds the messages in memory can read them.
use aes::Aes128;
use aes::cipher::block_padding::Pkcs7;
use aes::cipher::{BlockDecryptMut, BlockEncryptMut, KeyIvInit};
use anyhow::{Context, Result, ensure};
use crypto_bigint::modular::runtime_mod::{DynResidue, DynResidueParams};
use crypto_bigint::{Encoding, U1024};
use hkdf::Hkdf;
use sha2::Sha256;
use zeroize::Zeroizing;

/// The second group of RFC 2409. Everybody has agreed on that.
const PRIME: U1024 = U1024::from_be_hex(concat!(
    "FFFFFFFFFFFFFFFFC90FDAA22168C234C4C6628B80DC1CD129024E088A67CC74", "020BBEA63B139B22514A08798E3404DDEF9519B3CD3A431B302B0A6DF25F1437",
    "4FE1356D6D51C245E485B576625E7EC6F44C42E9A637ED6B0BFF5CB6F406B7ED", "EE386BFB5A899FA5AE9F24117C4B1FE649286651ECE65381FFFFFFFFFFFFFFFF"
));
const SIZE: usize = 128;
const BLOCK: usize = 16;

/// Nothing if this program wants them as they are
#[derive(Clone, Default)]
pub struct Key(Option<Zeroizing<[u8; BLOCK]>>);

fn power(base: &U1024, exponent: &U1024) -> U1024 { DynResidue::new(base, DynResidueParams::new(&PRIME)).pow(exponent).retrieve() }

/// The key, and what the other side needs to get the same one
pub fn agree(theirs: &[u8]) -> Result<(Key, Vec<u8>)> {
    // Some send zeros in front, or leave them out.
    let start = theirs.iter().position(|b| *b != 0).unwrap_or(theirs.len());
    let theirs = &theirs[start..];
    ensure!(theirs.len() <= SIZE, "too long for a key");
    let mut number = [0; SIZE];
    number[SIZE - theirs.len()..].copy_from_slice(theirs);
    let number = U1024::from_be_slice(&number);
    // With these, everybody would know the result.
    ensure!(number > U1024::ONE && number < PRIME.wrapping_sub(&U1024::ONE), "not a good key");
    let mut own = Zeroizing::new([0; SIZE]);
    getrandom::fill(&mut *own)?;
    // Below the prime
    own[0] &= 0x7f;
    let own = Zeroizing::new(U1024::from_be_slice(&*own));
    let shared = Zeroizing::new(power(&number, &own).to_be_bytes());
    let mut key = Zeroizing::new([0; BLOCK]);
    Hkdf::<Sha256>::new(None, &*shared).expand(&[], &mut *key).ok().context("no key")?;
    Ok((Key(Some(key)), power(&U1024::from_u8(2), &own).to_be_bytes().to_vec()))
}

impl Key {
    /// With what is needed to read it, apart from the key
    pub fn hide(&self, secret: &[u8]) -> Result<(Vec<u8>, Vec<u8>)> {
        let Some(key) = &self.0 else { return Ok((Vec::new(), secret.to_vec())) };
        let mut start = [0; BLOCK];
        getrandom::fill(&mut start)?;
        Ok((start.to_vec(), cbc::Encryptor::<Aes128>::new((&**key).into(), &start.into()).encrypt_padded_vec_mut::<Pkcs7>(secret)))
    }

    pub fn show(&self, start: &[u8], hidden: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
        let Some(key) = &self.0 else { return Ok(Zeroizing::new(hidden.to_vec())) };
        let start: [u8; BLOCK] = start.try_into().context("not the right parameters")?;
        let secret = cbc::Decryptor::<Aes128>::new((&**key).into(), &start.into()).decrypt_padded_vec_mut::<Pkcs7>(hidden);
        Ok(Zeroizing::new(secret.ok().context("it isn't for this session")?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_get_the_same() {
        for start in [0, 0x55] {
            // The other side does the same by hand.
            let mut own = [3; SIZE];
            own[0] = start;
            let own = U1024::from_be_slice(&own);
            let theirs = power(&U1024::from_u8(2), &own).to_be_bytes();
            let (key, ours) = agree(&[&[0; 3][..], &theirs].concat()).unwrap();
            let shared = power(&U1024::from_be_slice(&ours), &own).to_be_bytes();
            let mut same = [0; BLOCK];
            Hkdf::<Sha256>::new(None, &shared).expand(&[], &mut same).unwrap();
            assert_eq!(**key.0.as_ref().unwrap(), same);
        }
    }

    #[test]
    fn bad_keys() {
        for bad in [vec![], vec![0; SIZE], vec![1], vec![0xff; SIZE], PRIME.to_be_bytes().to_vec(), PRIME.wrapping_sub(&U1024::ONE).to_be_bytes().to_vec(), vec![1; SIZE + 1]] {
            assert!(agree(&bad).is_err());
        }
    }

    #[test]
    fn hide_and_show() {
        let key = agree(&[7; SIZE - 1]).unwrap().0;
        for size in [0, 1, 15, 16, 17, 1000] {
            let secret = vec![9; size];
            let (start, hidden) = key.hide(&secret).unwrap();
            assert!(hidden.len() > size && *key.show(&start, &hidden).unwrap() == secret);
            assert!(key.show(&start[1..], &hidden).is_err() && key.show(&start, &hidden[1..]).is_err());
        }
        assert_eq!(Key::default().hide(b"x").unwrap(), (vec![], b"x".to_vec()));
        assert_eq!(*Key::default().show(b"", b"x").unwrap(), b"x");
    }
}
