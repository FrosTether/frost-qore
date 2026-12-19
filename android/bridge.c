#include <jni.h>
#include <stdint.h>
#include <stddef.h>
#include <string.h>
extern int32_t frost_qore_wallet(uint32_t,const uint8_t*,size_t,uint8_t*,size_t,uint8_t*);
static void wipe(uint8_t *p,size_t n) {
    volatile uint8_t *v=p;
    while (n--) *v++=0;
}
JNIEXPORT jint JNICALL Java_dev_finux_qoin_Vault_core(JNIEnv *e,jclass c,jint mode,jbyteArray p,jbyteArray file,jbyteArray info) {
    (void)c;
    if(!p||!file||!info||mode<0||mode>2) return 1;
    jsize n=(*e)->GetArrayLength(e,p), m=(*e)->GetArrayLength(e,file);
    if(n<16||n>1024||m!=(mode==2?4096:26890)||(*e)->GetArrayLength(e,info)!=192)return 1;
    uint8_t pass[1024],out[192]={0};
    (*e)->GetByteArrayRegion(e,p,0,n,(jbyte*)pass);
    if((*e)->ExceptionCheck(e)){wipe(pass,sizeof pass);return 8;}
    jbyte *buf=(*e)->GetByteArrayElements(e,file,NULL);
    if(!buf){wipe(pass,sizeof pass);return 8;}
    int result=frost_qore_wallet(mode,pass,(size_t)n,(uint8_t*)buf,(size_t)m,out);
    wipe(pass,sizeof pass);
    (*e)->ReleaseByteArrayElements(e,file,buf,mode==1&&result==0?0:JNI_ABORT);
    if(result==0)(*e)->SetByteArrayRegion(e,info,0,192,(jbyte*)out);
    wipe(out,sizeof out);
    return result;
}
