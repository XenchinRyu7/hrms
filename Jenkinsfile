pipeline {
    agent any

    environment {
        REGISTRY       = "ghcr.io"
        REPO_OWNER     = "xenchinryu7"
        BACKEND_IMAGE  = "${REGISTRY}/${REPO_OWNER}/hrms-backend"
        FRONTEND_IMAGE = "${REGISTRY}/${REPO_OWNER}/hrms-frontend"
        IMAGE_TAG      = "${env.BUILD_NUMBER}-${env.GIT_COMMIT.take(7)}"
        GIT_REPO_URL   = "https://github.com/XenchinRyu7/hrms.git"
        TARGET_BRANCH  = "monolith"
    }

    stages {
        stage('Checkout') {
            steps {
                checkout scm
                script {
                    env.SHORT_SHA = sh(script: "git rev-parse --short HEAD", returnStdout: true).trim()
                    env.IMAGE_TAG = "${env.BUILD_NUMBER}-${env.SHORT_SHA}"
                }
                echo "Building Monolith Snapshot Tag: ${env.IMAGE_TAG}"
            }
        }

        stage('Build & Push Backend Image') {
            steps {
                withCredentials([usernamePassword(credentialsId: 'ghcr-credentials', usernameVariable: 'REG_USER', passwordVariable: 'REG_PASS')]) {
                    sh '''
                        echo "$REG_PASS" | docker login $REGISTRY -u "$REG_USER" --password-stdin
                        docker build -t $BACKEND_IMAGE:$IMAGE_TAG -t $BACKEND_IMAGE:latest ./backend
                        docker push $BACKEND_IMAGE:$IMAGE_TAG
                        docker push $BACKEND_IMAGE:latest
                    '''
                }
            }
        }

        stage('Build & Push Frontend Image') {
            steps {
                withCredentials([usernamePassword(credentialsId: 'ghcr-credentials', usernameVariable: 'REG_USER', passwordVariable: 'REG_PASS')]) {
                    sh '''
                        echo "$REG_PASS" | docker login $REGISTRY -u "$REG_USER" --password-stdin
                        docker build -t $FRONTEND_IMAGE:$IMAGE_TAG -t $FRONTEND_IMAGE:latest ./frontend
                        docker push $FRONTEND_IMAGE:$IMAGE_TAG
                        docker push $FRONTEND_IMAGE:latest
                    '''
                }
            }
        }

        stage('Update GitOps Manifests') {
            when {
                expression {
                    // Prevent infinite loop when Jenkins pushes manifest update commit
                    def msg = sh(script: "git log -1 --pretty=%B", returnStdout: true).trim()
                    return !msg.contains("[skip ci]")
                }
            }
            steps {
                withCredentials([usernamePassword(credentialsId: 'github-credentials', usernameVariable: 'GIT_USER', passwordVariable: 'GIT_PASS')]) {
                    sh '''
                        git config user.name "Jenkins CI"
                        git config user.email "jenkins@ethereal.local"

                        sed -i "s|image: ${BACKEND_IMAGE}:.*|image: ${BACKEND_IMAGE}:${IMAGE_TAG}|g" k8s/backend.yaml
                        sed -i "s|image: ${FRONTEND_IMAGE}:.*|image: ${FRONTEND_IMAGE}:${IMAGE_TAG}|g" k8s/frontend.yaml

                        git add k8s/backend.yaml k8s/frontend.yaml
                        git diff --staged --quiet || (
                            git commit -m "ci(gitops): bump monolith image tags to ${IMAGE_TAG} [skip ci]"
                            git push https://${GIT_USER}:${GIT_PASS}@github.com/XenchinRyu7/hrms.git HEAD:${TARGET_BRANCH}
                        )
                    '''
                }
            }
        }
    }

    post {
        always {
            sh 'docker logout $REGISTRY || true'
        }
        success {
            echo "Build & GitOps update complete. Argo CD will sync ${TARGET_BRANCH} to RKE."
        }
    }
}
